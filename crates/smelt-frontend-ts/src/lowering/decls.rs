//! Declaration lowering: functions and function expressions, classes (members,
//! virtual methods, construction), arrow-const decls, type aliases, interfaces,
//! enums, and the constructor-function idiom.

pub(in crate::lowering) mod anonymous_record;
mod arrows;
mod call_signature;
mod callable_object;
mod class_construction;
mod class_methods;
mod classes;
mod constructor;
pub(in crate::lowering) mod empty_interfaces;
mod enums;
#[expect(
    clippy::redundant_pub_crate,
    reason = "the context holds the evaluation statics; `pub` here would be an unreachable_pub"
)]
pub(crate) mod evaluation_statics;
mod field_definitions;
mod function_expressions;
mod functions;
mod implicit_any;
mod indexed_interface;
mod inferred_types;
mod inherited_statics;
pub(in crate::lowering) mod overload_bodies;
#[expect(
    clippy::redundant_pub_crate,
    reason = "the context holds the binding cells; `pub` here would be an unreachable_pub"
)]
pub(crate) mod shared_bindings;
pub(in crate::lowering) mod super_call;
pub(in crate::lowering) mod types_iface;
mod virtual_methods;
