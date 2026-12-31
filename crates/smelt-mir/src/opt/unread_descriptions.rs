//! Drops the descriptions of Python functions no call of the program reads.
//!
//! ```python
//! self.target(*self.args)      # self.target: Callable[[*Ts], None]
//! ```
//!
//! A call that passes a function value as many arguments as the run tells binds
//! them by the callee's own rules, which the callee is *described* with where
//! its value is made (`smelt_hir::PyCallStep::Describe`). The frontend describes
//! the functions of a program that spells such a call, before it knows the type
//! of what is called or passed: above, the type of `self.args` says how many
//! arguments there are, and the call is an ordinary one.
//!
//! With the whole program in MIR the question has an answer. Two operations read
//! a description: a call of a function value with packed arguments
//! (`smelt_hir::PyCallStep::Held`), and a call of a value of no static type,
//! which is an operation on that value ([`Rvalue::PyValueMethod`]). In a program
//! with neither, a description is a second, untyped version of each function
//! that nothing calls. The closure that is that version goes with it: nothing
//! reads it any more (see `unread_value`).

use smelt_hir::PyCallStep;

use crate::{BasicBlock, Callee, Mir, Rvalue, Statement, Terminator, opt::Pass};

/// See the module docs.
#[derive(Debug, Default)]
pub struct UnreadDescriptions;

impl Pass for UnreadDescriptions {
    fn run(&self, mir: &mut Mir) -> bool {
        let reads = mir
            .bodies()
            .flat_map(|body| body.blocks)
            .any(reads_descriptions);
        if reads {
            return false;
        }
        let mut changed = false;
        for body in mir.bodies_mut() {
            for block in body.blocks {
                let before = block.statements.len();
                block
                    .statements
                    .retain(|statement| !statement.value().is_some_and(describes));
                changed |= block.statements.len() != before;
            }
        }
        changed
    }
}

/// Whether `block` calls a function by its description, where it has one. Such
/// a call can raise, which makes it the end of its block, or a statement of a
/// closure's.
fn reads_descriptions(block: &BasicBlock) -> bool {
    let ending = match &block.terminator {
        Some(Terminator::Call {
            callee: Callee::Op(value, _),
            ..
        }) => Some(value.as_ref()),
        _ => None,
    };
    let stated = block.statements.iter().filter_map(Statement::value);
    stated.chain(ending).any(|value| {
        matches!(
            value,
            Rvalue::PyValueMethod { .. }
                | Rvalue::PyCallBinding {
                    step: PyCallStep::Held | PyCallStep::Method { .. },
                    ..
                }
        )
    })
}

/// Whether `value` describes a function.
const fn describes(value: &Rvalue) -> bool {
    matches!(
        value,
        Rvalue::PyCallBinding {
            step: PyCallStep::Describe { .. },
            ..
        }
    )
}
