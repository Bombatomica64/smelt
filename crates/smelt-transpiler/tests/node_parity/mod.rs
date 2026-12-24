//! Node parity tests, one module per feature.
//!
//! A new test goes into the module of its feature, or into a new module here.
//! Tests appended to the end of `node_parity_tests.rs` on two branches merge
//! into each other without a conflict; two modules do not.

mod absent_callees;
mod absent_instances;
mod absent_members;
mod absent_object_parameters;
mod absent_values;
mod asserted_values;
mod async_functions;
mod bounded_members;
mod bracket_keys;
mod builtin_receivers;
mod call_arguments;
mod call_attribution;
mod changed_lists;
mod coalesced_fallbacks;
mod console_streams;
mod const_objects;
mod control_flow;
mod destination_instances;
mod dictionary_copies;
mod early_references;
mod erased_reads;
mod function_keys;
mod function_lengths;
mod function_unions;
mod generic_union_arguments;
mod generic_union_containers;
mod generic_value_text;
mod in_bounds_reads;
mod inline_object_types;
mod instance_forms;
mod instance_printing;
mod int32_slots;
mod json_records;
mod keyof_records;
mod list_identity;
mod live_record_arguments;
mod loops;
mod mutating_calls;
mod narrowed_optionals;
mod null_type_arguments;
mod number_text;
mod one_type_argument_per_call;
mod operand_order;
mod optional_calls;
mod overloaded_callables;
mod parameter_defaults;
mod random_program_faults;
mod record_key_spelling;
mod refused_writes;
mod regexp_patterns;
mod regexp_state;
mod repeated_container_arguments;
mod root_instances;
mod selected_callbacks;
mod stated_type_arguments;
mod subclass_slots;
mod super_members;
mod text_appends;
mod union_arms;
mod union_type_arguments;
mod union_writes;
mod unread_values;
