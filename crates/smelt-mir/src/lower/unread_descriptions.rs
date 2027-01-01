//! Whether a program reads the descriptions of its Python functions.
//!
//! ```python
//! self.target(*self.args)      # self.target: Callable[[*Ts], None]
//! ```
//!
//! A call that passes a function value as many arguments as the run tells binds
//! them by the callee's own rules, which the callee is *described* with where
//! its value is made ([`PyCallStep::Describe`]). The frontend describes the
//! functions of a program that spells such a call, before it knows the type of
//! what is called or passed: above, the type of `self.args` says how many
//! arguments there are, and the call is an ordinary one.
//!
//! With the whole program in HIR the question has an answer. Two operations read
//! a description: a call of a function value with packed arguments
//! ([`PyCallStep::Held`]), and a call of a value of no static type, which is an
//! operation on that value ([`ExprKind::PyValueMethod`], or [`PyCallStep::Method`]
//! where its arguments are unpacked). In a program with neither, a description is
//! a second, untyped version of each function that nothing calls, and lowering
//! leaves it out. The passes that ask which values may be of another type than
//! they say ([`crate::seen_at`]) must not see its body.

use smelt_hir::{Crate, ExprKind, PyCallStep};

/// Whether a call of `krate` binds its arguments by the description of what it calls.
pub(super) fn descriptions_are_read(krate: &Crate) -> bool {
    let mut held = krate.bodies.iter().flat_map(|body| &body.exprs);
    held.any(|expr| {
        matches!(
            expr.kind,
            ExprKind::PyValueMethod { .. }
                | ExprKind::PyCallBinding {
                    step: PyCallStep::Held | PyCallStep::Method { .. },
                    ..
                }
        )
    })
}
