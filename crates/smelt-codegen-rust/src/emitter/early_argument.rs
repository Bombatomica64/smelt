//! Arguments of a method that changes a collection held in an object.
//!
//! Rust takes the receiver before the arguments, so
//! `s.0.borrow_mut().m.insert(s.0.borrow().k.clone(), 1.0)` finds the object
//! borrowed when it reads the key. JavaScript has read the arguments before the
//! collection changes, and so does this form:
//!
//! ```text
//! { let smelt_key = s.0.borrow().k.clone(); s.0.borrow_mut().m.insert(smelt_key, 1.0) }
//! ```

use super::FunctionEmitter;
use crate::rust::RustExpr;
use smelt_mir::{Operand, Place};

/// An argument, and the `let` that evaluates it early if it needs one.
pub(super) struct EarlyArgument {
    /// The `let`, or nothing.
    pub(super) binding: String,
    /// The argument as the call spells it.
    pub(super) text: RustExpr,
}

impl EarlyArgument {
    /// `value` bound as `name` by a `let`.
    pub(super) fn bound(name: &str, value: &RustExpr) -> Self {
        Self {
            binding: format!("let {name} = {}; ", value.delimited()),
            text: RustExpr::path(name),
        }
    }

    /// The `let`, and a reference to what it binds.
    pub(super) fn by_reference(self) -> (String, RustExpr) {
        let reference = RustExpr::loose(format!("&{}", self.text.tight()));
        (self.binding, reference)
    }
}

impl FunctionEmitter<'_> {
    /// Whether `argument` is evaluated before a call takes `receiver` to change
    /// it: both reach into an object, and it may be the same one.
    pub(super) const fn is_read_early(receiver: &Place, argument: &Operand) -> bool {
        !matches!(receiver, Place::Local(_))
            && matches!(
                argument,
                Operand::Copy(Place::Field { .. } | Place::Index { .. })
                    | Operand::Move(Place::Field { .. } | Place::Index { .. })
            )
    }

    /// `argument`, rendered as `text`, of a call that changes `receiver`; bound
    /// as `name` when it is read early.
    pub(super) fn argument_before_guard(
        receiver: &Place,
        argument: &Operand,
        text: RustExpr,
        name: &str,
    ) -> EarlyArgument {
        if Self::is_read_early(receiver, argument) {
            return EarlyArgument::bound(name, &text);
        }
        EarlyArgument {
            binding: String::new(),
            text,
        }
    }
}

/// `call` after `bindings`, in a block when there are any.
pub(super) fn in_block(bindings: &str, call: RustExpr) -> RustExpr {
    if bindings.is_empty() {
        return call;
    }
    RustExpr::atom(format!("{{ {bindings}{} }}", call.delimited()))
}
