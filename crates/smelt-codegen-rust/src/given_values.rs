//! Whether a test of a parameter reads the very value the caller gave.
//!
//! ```ts
//! function fold<T, U>(items: T[], start?: U): U {
//!   if (start == null) start = items[0] as unknown as U;
//! ```
//!
//! `start` may hold a missing element, but never where it is tested: no way
//! leads from the assignment back to the test. A caller that gives a missing
//! value itself is judged by what the function asks of it
//! ([`HeldMissing::is_asked_by`](crate::missing_elements::HeldMissing::is_asked_by)).
//!
//! Only a bare value of a type parameter is known so. A container keeps what an
//! earlier call put in it, and a variable a closure captures is assigned whenever
//! the closure runs. `given_sound` in `proofs/src/GivenValues.antt` proves the rule.
#![expect(
    clippy::redundant_pub_crate,
    reason = "the rule is shared with the lifting"
)]

use smelt_hir::Type;
use smelt_mir::{BasicBlock, BodyOwner, LocalDecl, LocalId, Mir, flow_graph::FlowGraph};

use crate::type_param_uses::closures_made;

/// Whether `local`, read in the block at `block` of a body, holds there a bare value
/// of a type parameter as the caller gave it: no assignment to it can run before.
/// The block itself counts whole, whatever the order in it.
pub(crate) fn holds_given(
    mir: &Mir,
    (owner, locals, blocks): (BodyOwner, &[LocalDecl], &[BasicBlock]),
    local: LocalId,
    block: usize,
) -> bool {
    let is_bare = locals.get(local.index()).is_some_and(|decl| {
        let payload = smelt_hir::type_normalize::peel_optional(&mir.types, decl.ty).0;
        matches!(mir.types.get(payload), Some(Type::TypeParam { .. }))
    });
    let is_captured = || {
        closures_made(blocks)
            .filter_map(|id| mir.closure(id))
            .flat_map(|closure| &closure.captures)
            .any(|capture| capture.source_local == local)
    };
    // A closure is called with what the function that made it finds.
    if !is_bare || matches!(owner, BodyOwner::Closure(_)) || is_captured() {
        return false;
    }
    let assigns = |body: &BasicBlock| {
        let mut ways_out = body
            .terminator
            .iter()
            .flat_map(smelt_mir::Terminator::edges);
        ways_out.any(|edge| edge.defines == Some(local))
            || body.statements.iter().any(|run| run.defs() == Some(local))
    };
    let entered_from = FlowGraph::with_yields(blocks, block).predecessors();
    let before = FlowGraph::new(block, entered_from).post_order([block]);
    !before.iter().filter_map(|at| blocks.get(*at)).any(assigns)
}
