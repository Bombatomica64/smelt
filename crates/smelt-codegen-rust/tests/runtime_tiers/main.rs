//! The runtime tiers: every TypeScript fixture here is lowered to a crate whose
//! generated tests are compiled and RUN, so a green result means each
//! generated `expect(...)` held at runtime.
//!
//! One test binary holds every tier, one module per tier: a separate binary per
//! tier linked the whole compiler again for each of ~80 tiers. Each tier is
//! `#[ignore]`d because it builds real crates; run one with its module path as
//! the filter:
//!
//! ```sh
//! cargo test -p smelt-codegen-rust --test runtime_tiers -- --ignored abort_reason_runtime::
//! ```
//!
//! A new tier is a new module file in this directory, declared below
//! (`scripts/check_ci_gates.py` fails on an undeclared one).

#[path = "../harness/mod.rs"]
mod harness;

mod abort_reason_runtime;
mod abort_signal_runtime;
mod ambient_declaration_runtime;
mod arguments_arity_runtime;
mod array_hole_allocation_runtime;
mod array_index_undefined_runtime;
mod blob_runtime;
mod boxed_primitive_runtime;
mod callable_object_identity_runtime;
mod callback_destructuring_runtime;
mod class_accessor_runtime;
mod class_identity_runtime;
mod closure_try_catch_runtime;
mod compact_callback_runtime;
mod construct_semantics_runtime;
mod cycle_collection_runtime;
mod define_properties_runtime;
mod erased_call_dispatch_runtime;
mod erased_class_method_runtime;
mod erased_element_read_runtime;
mod erased_host_member_runtime;
mod erased_host_roundtrip_runtime;
mod erased_to_list_arms_runtime;
mod event_emitter_runtime;
mod fetch_init_runtime;
mod fetch_response_runtime;
mod fetch_types_runtime;
mod field_key_fingerprint_runtime;
mod form_data_runtime;
mod function_statics_runtime;
mod generator_runtime;
mod global_namespace_value_runtime;
mod guarded_throw_runtime;
mod harness_contract_runtime;
mod host_erasure_runtime;
mod host_representation_runtime;
mod js_value_semantics_runtime;
mod json_stringify_fidelity_runtime;
mod json_stringify_runtime;
mod list_reference_semantics_runtime;
mod logical_operand_runtime;
mod loop_await_runtime;
mod map_lookup_runtime;
mod map_reference_runtime;
mod math_round_runtime;
mod memory_ownership_runtime;
mod module_global_shapes_runtime;
mod named_function_expression_runtime;
mod node_http_runtime;
mod object_create_runtime;
mod object_key_order_runtime;
mod object_model_runtime;
mod object_shape_reference_semantics_runtime;
mod optional_record_field_runtime;
mod overload_shape_runtime;
mod private_member_call_runtime;
mod projected_receiver_place_runtime;
mod promise_value_fidelity_runtime;
mod proto_accessor_runtime;
mod reference_identity_runtime;
mod regex_replacer_arguments_runtime;
mod regexp_compile_cache_runtime;
mod request_runtime;
mod response_runtime;
mod runtime_type_test_runtime;
mod set_membership_runtime;
mod stdlib_boundary_runtime;
mod symbol_key_runtime;
mod text_codec_runtime;
mod this_receiver_runtime;
mod throwing_callback_runtime;
mod thrown_payload_runtime;
mod timer_runtime;
mod truthiness_and_await_runtime;
mod try_finally_runtime;
mod type_param_render_scope_runtime;
mod typed_array_runtime;
mod union_receiver_runtime;
mod uri_decode_throw_runtime;
mod uri_transcode_runtime;
mod vitest_async_matcher_runtime;
mod web_crypto_runtime;
