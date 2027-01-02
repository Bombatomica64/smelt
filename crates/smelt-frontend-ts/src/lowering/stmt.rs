//! Statement lowering: control flow, assignments and local declarations.

mod asserted_record_writes;
mod assignments;
mod blocks;
mod control_flow;
pub(in crate::lowering) mod destructured_pattern;
mod destructuring;
mod for_each;
mod generators;
mod if_statement;
mod iterable_values;
mod iterator_protocol;
mod local_declarations;
mod local_functions;
mod negative_index;
mod stateful_iterator;
pub(in crate::lowering) mod statements;
mod switch_fallthrough;
mod switch_statement;
