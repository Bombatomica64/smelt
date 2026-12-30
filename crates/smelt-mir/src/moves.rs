//! How each operation of a program moves its values, read off the op table
//! ([`smelt_hir::moves`]).

use smelt_hir::moves::{Moved, Moves};

use crate::{MirListSpliceItem, Operand, Rvalue};

/// The operands of a value, each with what is done with it.
type Operands<'value> = Vec<(&'value Operand, Moved)>;

/// Adds the operands of one field, of the table's kind for it, with what the line says.
macro_rules! moved_field {
    ($found:ident, $line:ident, one, $field:ident) => {
        if let Some(moved) = $line.next() {
            $found.push(($field, moved));
        }
    };
    ($found:ident, $line:ident, opt, $field:ident) => {
        if let Some(moved) = $line.next() {
            $found.extend($field.into_iter().map(|operand| (operand, moved)));
        }
    };
    ($found:ident, $line:ident, many, $field:ident) => {
        if let Some(moved) = $line.next() {
            $found.extend($field.into_iter().map(|operand| (operand, moved)));
        }
    };
    ($found:ident, $line:ident, splice, $field:ident) => {
        if let Some(moved) = $line.next() {
            $found.extend($field.into_iter().map(|item| {
                let MirListSpliceItem { value, spread } = item;
                (value, if *spread { moved.spread() } else { moved })
            }));
        }
    };
    ($found:ident, $line:ident, symbol_pairs, $field:ident) => {
        if let Some(moved) = $line.next() {
            $found.extend($field.into_iter().map(|(_, operand)| (operand, moved)));
        }
    };
    ($found:ident, $line:ident, { $key:ty }, $field:ident) => {
        if let Some(moved) = $line.next() {
            $found.extend($field.into_iter().map(|(_, operand)| (operand, moved)));
        }
    };
    ($found:ident, $line:ident, $data:tt, $field:ident) => {{
        let _ = $field;
    }};
}

/// Generates the reading of the `moves` facts.
macro_rules! define_moves {
    ($(
        $(#[$meta:meta])*
        $name:ident $({ $($(#[$field_meta:meta])* $field:ident : $kind:tt $(@ $role:tt)?),* $(,)? })?
        $($fact:ident $fact_value:tt)*
        => $display:tt;
    )*) => {
        impl Rvalue {
            /// How this operation moves its values, if anybody described it.
            #[expect(
                unused_variables,
                clippy::wildcard_enum_match_arm,
                reason = "each arm binds every field and a fact reads the ones it needs; the forms the table has not are read by hand"
            )]
            fn moves(&self) -> Option<Moves> {
                match self {
                    $(Self::$name $({ $($field,)* })? => smelt_hir::op_moves!($($fact $fact_value)*),)*
                    _ => None,
                }
            }

            /// The operands of an operation somebody described, each with what is done
            /// with it, and what the operation gives.
            #[expect(
                unused_mut,
                unused_variables,
                clippy::wildcard_enum_match_arm,
                reason = "an operation without operands adds none; the forms the table has not are read by hand"
            )]
            pub(crate) fn moved(&self) -> Option<(Operands<'_>, Moved)> {
                let moves = self.moves()?;
                let mut line = moves.operands.iter().copied();
                let mut found = Vec::new();
                match self {
                    $(Self::$name $({ $($field,)* })? => {
                        $($(moved_field!(found, line, $kind, $field);)*)?
                    })*
                    _ => {}
                }
                Some((found, moves.gives))
            }

            /// [`Self::moved`], to rewrite the operands.
            #[expect(
                unused_mut,
                unused_variables,
                clippy::wildcard_enum_match_arm,
                reason = "an operation without operands adds none; the forms the table has not are read by hand"
            )]
            pub(crate) fn moved_mut(&mut self) -> Option<(Vec<(&mut Operand, Moved)>, Moved)> {
                let moves = self.moves()?;
                let mut line = moves.operands.iter().copied();
                let mut found = Vec::new();
                match self {
                    $(Self::$name $({ $($field,)* })? => {
                        $($(moved_field!(found, line, $kind, $field);)*)?
                    })*
                    _ => {}
                }
                Some((found, moves.gives))
            }
        }
    };
}

smelt_hir::for_each_op!(define_moves);
