//! What other analyses say of a program that the model is made from. The
//! generated code asks the same questions, so they are answered once.

use std::collections::HashSet;

use smelt_hir::Symbol;

use crate::Mir;
use crate::arm_fields::ArmFields;
use crate::borrow_region::FieldNames;
use crate::list_borrow::{ListBorrowFacts, ListWrites};
use crate::list_chains::ListChains;

/// The answers for one program.
#[derive(Debug)]
pub struct Facts {
    /// Which list element reads may hold their list's borrow.
    pub borrows: ListBorrowFacts,
    /// Which lists each statement may write.
    pub(super) writes: ListWrites,
    /// Which list methods in a row are one loop.
    pub chains: ListChains,
    /// The temporaries that only name a field: the generated code reads the field
    /// where the temporary is used.
    pub names: FieldNames,
    /// The narrowings that only serve to read a field: the generated code takes
    /// the field where the union is.
    pub arms: ArmFields,
}

impl Facts {
    /// The answers for `mir`, whose classes `handles` have handles for instances.
    #[must_use]
    pub fn of(mir: &Mir, handles: &HashSet<Symbol>) -> Self {
        let (borrows, writes) = ListBorrowFacts::with_writes(mir);
        Self {
            chains: ListChains::of(mir, &writes),
            borrows,
            writes,
            names: FieldNames::compute(mir),
            arms: ArmFields::compute(mir, handles),
        }
    }
}
