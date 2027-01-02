//! [`Runs`] of every MIR operation: from the op table, and here for the operations that
//! only MIR has or that it spells itself.

use smelt_hir::{Conversion, Runs};

use crate::{Operand, Rvalue};

/// Generates [`Rvalue::runs`] from the op table's `runs` facts.
macro_rules! define_rvalue_runs {
    ($(
        $name:ident $({ $($field:ident : $kind:tt $(@ $role:tt)?),* $(,)? })?
        $($fact:ident $fact_value:tt)*
        => $display:tt;
    )*) => {
        impl Rvalue {
            /// The program code that this operation may run; empty where it runs none.
            #[expect(
                unused_variables,
                reason = "each arm binds every field; a fact reads the ones it needs"
            )]
            pub(crate) fn runs(&self) -> Vec<Runs<'_, Operand>> {
                match self {
                    $(
                        Self::$name $({ $($field,)* })? => {
                            smelt_hir::op_runs!($($fact $fact_value)*)
                        }
                    )*
                    // A method picked at run time, or other code while this one waits.
                    Self::UnionMethod { .. }
                    | Self::BoundMethod { .. }
                    | Self::BoundField { .. }
                    | Self::ExternalClassInstance { .. }
                    | Self::Await(_)
                    | Self::GeneratorYield { .. } => vec![Runs::Anything],
                    Self::Binary { op, lhs, rhs } => Runs::binary(*op, lhs, rhs),
                    Self::Unary { op, operand } => Runs::unary(*op, operand),
                    Self::GlobalTextPush { piece, .. } => vec![Runs::converts([piece])],
                    Self::Set(items) => vec![Runs::compares(items)],
                    Self::Dict(entries) => {
                        let keys = || entries.iter().map(|(key, _)| key);
                        vec![Runs::compares(keys()), Runs::converts(keys())]
                    }
                    Self::Use(_)
                    | Self::StoreBack(_)
                    | Self::DictEntryPush { .. }
                    | Self::List(_)
                    | Self::Tuple(_)
                    | Self::Struct { .. }
                    | Self::Closure { .. }
                    | Self::GlobalGet { .. }
                    | Self::GlobalSet { .. } => Vec::new(),
                }
            }
        }
    };
}

smelt_hir::for_each_op!(define_rvalue_runs);
