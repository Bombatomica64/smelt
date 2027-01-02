//! Expression lowering: the dispatch over expression shapes (`dispatch`) and
//! one module per expression family (operators, conditions and conditionals,
//! templates, `await`, literals, member access and value references).

mod arguments;
pub(in crate::lowering) mod array_literals;
mod awaits;
pub(in crate::lowering) mod bound_methods;
mod condition;
mod conditional;
mod dispatch;
mod joins;
mod logical;
pub(in crate::lowering) mod member_access;
pub(in crate::lowering) mod object_literals;
pub(in crate::lowering) mod operators;
mod references;
mod templates;
