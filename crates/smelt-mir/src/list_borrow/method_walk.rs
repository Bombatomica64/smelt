//! The loops of `xs.forEach(..)` whose body may write the list they walk.
//!
//! JavaScript reads the length of the list once, when the method starts, and
//! skips an index that is no longer there. The loop lowering builds reads the
//! length on every turn, which is the same as long as nothing adds elements
//! while it runs: then the live length never passes the starting one. Only a
//! loop whose body may write the list needs the starting length as well.

use std::collections::{HashMap, HashSet, VecDeque};

use super::ListWrites;
use crate::{
    BasicBlock, BlockId, BodyOwner, LocalId, Mir, MirBody, Operand, Place, Rvalue, Statement,
    Terminator,
};

/// One loop lowering marked as an array method's walk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MethodWalk {
    /// The body holding the loop.
    pub body: BodyOwner,
    /// The loop's header: `length = len(list); more = index < length; if more`.
    pub header: BlockId,
    /// The list walked.
    pub list: LocalId,
}

/// The marked loops of `mir` whose body may write the list walked, or may not
/// be proven to leave it alone.
#[must_use]
pub fn method_walks_that_write(mir: &Mir) -> Vec<MethodWalk> {
    let marked = mir
        .bodies()
        .any(|body| body.blocks.iter().any(|block| block.method_walk));
    if !marked {
        return Vec::new();
    }
    let writes = ListWrites::compute(mir);
    let mut writing = Vec::new();
    for body in mir.bodies() {
        for header in body.blocks {
            if let Some((list, inside)) = walk_parts(header)
                && writes_in_loop(body, &writes, (header.id, inside), list)
            {
                writing.push(MethodWalk {
                    body: body.owner,
                    header: header.id,
                    list,
                });
            }
        }
    }
    writing
}

/// Whether a statement of the loop that `header` starts, whose body is entered at
/// `inside`, may write `list`.
fn writes_in_loop(
    body: MirBody<'_>,
    writes: &ListWrites,
    (header, inside): (BlockId, BlockId),
    list: LocalId,
) -> bool {
    let positions: HashMap<BlockId, usize> =
        body.blocks.iter().map(|block| block.id).zip(0..).collect();
    let mut seen = HashSet::from([header, inside]);
    let mut open = VecDeque::from([inside]);
    while let Some(id) = open.pop_front() {
        let known = positions.get(&id).copied();
        let found = known.and_then(|position| {
            let index = u32::try_from(position).ok()?;
            Some((index, body.blocks.get(position)?))
        });
        let Some((position, block)) = found else {
            return true;
        };
        let count = u32::try_from(block.statements.len()).unwrap_or(u32::MAX);
        let mut sites = (0..count).chain([u32::MAX]);
        if sites.any(|site| writes.at(body.owner, (position, site)).contains(&list)) {
            return true;
        }
        let edges = block.terminator.iter().flat_map(Terminator::edges);
        open.extend(
            edges
                .map(|edge| edge.target)
                .filter(|next| seen.insert(*next)),
        );
    }
    false
}

/// The list a marked header walks and the block its loop body starts at.
pub(super) fn walk_parts(header: &BasicBlock) -> Option<(LocalId, BlockId)> {
    if !header.method_walk {
        return None;
    }
    let Some(Statement::Assign {
        value: Rvalue::Len {
            operand: Operand::Copy(Place::Local(list)),
        },
        ..
    }) = header.statements.first()
    else {
        return None;
    };
    let Some(Terminator::Switch { then_block, .. }) = &header.terminator else {
        return None;
    };
    Some((*list, *then_block))
}
