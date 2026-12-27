//! Python parity tests, one module per feature.
//!
//! A new test goes into the module of its feature, or into a new module here.
//! Tests appended to the end of `python_parity_tests.rs` on two branches merge
//! into each other without a conflict; two modules do not.

mod any_calls;
mod argument_types;
mod assertion_errors;
mod bool_in_an_int;
mod bounds;
mod call_arguments;
mod changed_lists;
mod class_attribute_defaults;
mod class_construction;
mod class_dispatch;
mod class_methods_across_modules;
mod class_names;
mod collection_walks;
mod container_text;
mod control_flow;
mod dict_key_type_parameters;
mod dict_keys;
mod dynamic_values;
mod early_references;
mod empty_displays;
mod float_dict_keys;
mod float_text;
mod flow_narrowing;
mod function_identity;
mod function_type_arguments;
mod generic_call_joins;
mod generic_callables;
mod generic_classes;
mod generic_container_operations;
mod generic_programs;
mod generic_union_containers;
mod imported_definitions;
mod init_on_the_instance;
mod instance_tests;
mod int_enums;
mod int_in_a_float;
mod item_methods;
mod list_copies;
mod literal_types;
mod loops;
mod method_arguments;
mod module_values;
mod nested_and_decorated;
mod object_text;
mod operand_order;
mod printed_text;
mod program_decorators;
mod stored_attributes;
mod stored_class_attributes;
mod subclass_slots;
mod super_members;
mod text_appends;
mod text_walks;
mod tuple_keys;
mod tuple_loops;
mod type_parameter_text;
mod type_var_tuples;
mod union_type_arguments;
mod unset_attributes;
mod value_positions;
mod wider_names;
mod written_equality;
