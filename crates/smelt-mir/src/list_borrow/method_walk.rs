//! The loops of `xs.forEach(..)` whose body may write the list they walk.
//!
//! JavaScript reads the length of the list once, when the method starts, and
//! skips an index that is no longer there. The loop lowering builds reads the
//! length on every turn, which is the same as long as nothing adds elements
//! while it runs: then the live length never passes the starting one. Only a
//! loop whose body may write the list needs the starting length as well.

use std::collections::HashMap;

use super::element_local::Stretch;
use super::{Analysis, BodyFacts};
use crate::{BlockId, BodyKey, LocalId, Mir, Operand, Place, Rvalue, Statement, Terminator};

/// One loop lowering marked as an array method's walk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MethodWalk {
    /// The body holding the loop.
    pub body: BodyKey,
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
    let mut analysis = Analysis::new(mir);
    analysis.solve_effects();
    let mut writing = Vec::new();
    let mut pending = Vec::new();
    for body in &analysis.bodies {
        let mut effects = HashMap::new();
        for (position, header) in body.blocks.iter().enumerate() {
            let Some((list, inside)) = header.method_walk.then(|| walk_parts(header)).flatten()
            else {
                continue;
            };
            if analysis.unpublished(body, list) {
                continue;
            }
            let walk = MethodWalk {
                body: body.key,
                header: header.id,
                list,
            };
            let until = (u32::try_from(position).unwrap_or(u32::MAX), 0);
            let requirements = block_position(body, inside).and_then(|from| {
                analysis
                    .writes_between(
                        body,
                        list,
                        Stretch {
                            from: (from, 0),
                            until,
                        },
                        &mut effects,
                    )
                    .ok()
            });
            match requirements {
                Some(requirements) if requirements.is_empty() => {}
                Some(requirements) => pending.push((walk, requirements)),
                None => writing.push(walk),
            }
        }
    }
    let solved = analysis.solve_requirements(
        pending
            .iter()
            .flat_map(|(_, requirements)| requirements.iter().copied()),
    );
    writing.extend(
        pending
            .into_iter()
            .filter(|(_, requirements)| {
                requirements
                    .iter()
                    .any(|requirement| !matches!(solved.get(requirement), Some(Ok(_))))
            })
            .map(|(walk, _)| walk),
    );
    writing
}

/// The list a marked header walks and the block its loop body starts at.
fn walk_parts(header: &crate::BasicBlock) -> Option<(LocalId, BlockId)> {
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

/// The index of block `id` in `body`.
fn block_position(body: &BodyFacts<'_>, id: BlockId) -> Option<u32> {
    let position = body.blocks.iter().position(|block| block.id == id)?;
    u32::try_from(position).ok()
}
