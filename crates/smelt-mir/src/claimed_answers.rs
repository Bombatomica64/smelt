//! The answers that are read at a claimed type right after their call.
//!
//! ```text
//! t2 = pipe(text, steps) -> block 1
//! block 1: t3 = claimed_read t2 as string
//! ```
//!
//! [`Rvalue::ClaimedRead`] looks at a temporary that holds what a call answered. Where
//! that is all the temporary is for, the crate has none: the call is written in the read,
//! which takes the value. Nothing runs between the two, as the read is the first
//! statement of a block that only the call goes on to.

use std::collections::HashMap;

use crate::{Body, LocalId, Rvalue, Statement, Terminator};

/// By temporary of `body` that is not written, the local its claimed read fills.
#[must_use]
pub fn answers_claimed_at_once(body: Body<'_>) -> HashMap<LocalId, LocalId> {
    let mut claimed = HashMap::new();
    let mut read_in = HashMap::new();
    for block in body.blocks {
        if let Some(Terminator::Call {
            dest,
            target,
            unwind: None,
            ..
        }) = &block.terminator
            && let Some(Statement::Assign {
                dest: filled,
                value: Rvalue::ClaimedRead { value, .. },
            }) = body
                .blocks
                .get(target.index())
                .and_then(|next| next.statements.first())
            && value.local() == Some(*dest)
        {
            claimed.insert(*dest, *filled);
            read_in.insert(*target, *dest);
        }
    }
    if claimed.is_empty() {
        return claimed;
    }
    let mut entered = HashMap::new();
    for block in body.blocks {
        for next in block.terminator.iter().flat_map(Terminator::successors) {
            let edges: &mut usize = entered.entry(next).or_default();
            *edges = edges.saturating_add(1);
        }
    }
    for (block, answer) in read_in {
        if entered.get(&block) != Some(&1) {
            claimed.remove(&answer);
        }
    }
    let once = body.single_use_temps();
    claimed.retain(|answer, _| once.contains(answer));
    claimed
}
