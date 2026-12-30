//! What a call answered, read at its claimed type in the expression that makes the call.
//!
//! ```text
//! word = match pipe(text, steps) { SmeltUnknown::String(smelt_value) => smelt_value, .. };
//! ```
//!
//! Which answers have no temporary is [`answers_claimed_at_once`]'s to say. What such a
//! call answered is taken, not copied.

use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;

use smelt_mir::{Body, LocalId, Operand, answers_claimed_at_once};

use super::{EmitError, FunctionEmitter};
use crate::rust::RustExpr;

/// The answers of one body that are read where they are made.
#[derive(Default)]
pub(super) struct ClaimedAnswers {
    /// The temporaries that are not written; computed on first use.
    unwritten: OnceCell<HashMap<LocalId, LocalId>>,
    /// The last of them whose call was rendered, and the call.
    held: RefCell<Option<(LocalId, RustExpr)>>,
}

impl FunctionEmitter<'_> {
    /// Hold back `call`, which answers `dest`, for the read that follows; whether one does.
    pub(super) fn hold_claimed_answer(&self, dest: LocalId, call: &RustExpr) -> bool {
        let unwritten = self.claimed_answers.unwritten.get_or_init(|| {
            answers_claimed_at_once(Body {
                locals: &self.function.locals,
                blocks: &self.function.blocks,
            })
        });
        let is_held = unwritten.contains_key(&dest);
        if is_held {
            *self.claimed_answers.held.borrow_mut() = Some((dest, call.clone()));
            self.mark_local_declared(dest);
        }
        is_held
    }

    /// What a claimed read matches on, and whether that is the value itself, as at its
    /// last use, not a reference to it.
    pub(super) fn claimed_answer(&self, value: &Operand) -> Result<(RustExpr, bool), EmitError> {
        match &*self.claimed_answers.held.borrow() {
            Some((dest, call)) if value.local() == Some(*dest) => Ok((call.clone(), true)),
            _ if matches!(value, Operand::Move(_)) => Ok((self.operand_expr(value)?, true)),
            _ => Ok((self.operand_expr(value)?.looked_at(), false)),
        }
    }
}
