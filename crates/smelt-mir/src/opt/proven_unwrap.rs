//! Unwrap a narrowed optional once, where the test proves it present.
//!
//! Lowering reads a narrowed optional at its payload type wherever the source
//! uses it, so each use unwraps it again. A hand-written port unwraps it once,
//! at the test, and uses the value from there on:
//!
//! ```ts
//! if (source == null) return true;      // let Some(source) = source else { return true };
//! const keys = Object.keys(source);     // keys(&source)
//! for (const key of keys) source[key];  // source.get(key)
//! ```
//!
//! For each optional with several proven reads into temporaries
//! ([`crate::narrowing::proven_reads`]), this pass unwraps it at the start of
//! the closest block that dominates them all and that the optional is known
//! present on entry to, and every one of those temporaries becomes that value.
//! With no such block the reads stay as they are.
//!
//! Requirements. Behaviour: the value read is the one the optional holds at each
//! read, so no write of the optional may come between the unwrap and a read
//! that does not pass the unwrap again; and nothing unwraps on a path where the
//! optional may be absent. Types: the shared value has the payload type each
//! temporary had; no local changes type.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::Pass;
use super::shared_locals::SharedLocals;
use crate::flow_graph::{FlowGraph, successors_with_yields};
use crate::narrowing::{ProvenReads, proven_reads};
use crate::{
    BasicBlock, BlockId, Body, GlobalProjection, LocalDecl, LocalId, LocalInit, LocalKind, Mir,
    MirBody, Operand, Place, ReadMut, Rvalue, Statement,
};

/// See the module docs. Runs once, before the fixpoint passes.
#[derive(Debug, Default)]
pub struct ProvenUnwrap;

impl Pass for ProvenUnwrap {
    fn run(&self, mir: &mut Mir) -> bool {
        let shared = SharedLocals::of(mir);
        let plans: Vec<_> = mir.bodies().map(|body| plan(mir, body, &shared)).collect();
        let (functions, closures) = plans.split_at(mir.functions.len().min(plans.len()));
        let mut changed = false;
        for (function, unwraps) in mir.functions.iter_mut().zip(functions) {
            changed |= apply(&mut function.locals, &mut function.blocks, unwraps);
        }
        for (closure, unwraps) in mir.closures.iter_mut().zip(closures) {
            changed |= apply(&mut closure.locals, &mut closure.blocks, unwraps);
        }
        changed
    }
}

/// One optional to unwrap once.
struct Unwrap {
    /// The optional.
    optional: LocalId,
    /// The block to unwrap it at the start of.
    block: BlockId,
    /// The temporaries that held the payload.
    temps: Vec<LocalId>,
}

/// The unwraps `body` can share.
fn plan(mir: &Mir, body: MirBody<'_>, shared: &SharedLocals) -> Vec<Unwrap> {
    let reads: BTreeMap<LocalId, ProvenReads> = proven_reads(mir, body, shared)
        .into_iter()
        .filter(|(_, reads)| reads.at.len() > 1)
        .collect();
    if reads.is_empty() {
        return Vec::new();
    }
    let counts = body.view().assignment_counts();
    let mut tree = None;
    reads
        .into_iter()
        .filter_map(|(optional, proven)| {
            let temps: Vec<(LocalId, BlockId)> = proven
                .at
                .iter()
                .filter_map(|&(block, position)| {
                    let temp = body
                        .blocks
                        .get(block.index())?
                        .statements
                        .get(position)?
                        .defs()?;
                    (body.view().is_temp(temp) && counts.get(&temp) == Some(&1))
                        .then_some((temp, block))
                })
                .collect();
            if temps.len() < 2 {
                return None;
            }
            let dominators = tree.get_or_insert_with(|| {
                FlowGraph::with_yields(body.blocks, body.entry.index()).dominators()
            });
            let mut above =
                dominators.closest_common(temps.iter().map(|(_, block)| block.index()))?;
            let block = loop {
                let id = body.blocks.get(above)?.id;
                if proven.present_in.contains(&id) {
                    break id;
                }
                above = dominators.immediate(above)?;
            };
            let stale = writes(body.view(), optional)
                .into_iter()
                .any(|written| reaches_around(body.blocks, written, block, &temps));
            (!stale).then(|| Unwrap {
                optional,
                block,
                temps: temps.into_iter().map(|(temp, _)| temp).collect(),
            })
        })
        .collect()
}

/// The blocks that write `local`.
fn writes(body: Body<'_>, local: LocalId) -> Vec<BlockId> {
    body.blocks
        .iter()
        .filter(|block| {
            let terminator = block.terminator.iter().filter_map(crate::Terminator::defs);
            block
                .statements
                .iter()
                .filter_map(Statement::defs)
                .chain(terminator)
                .any(|defined| defined == local)
        })
        .map(|block| block.id)
        .collect()
}

/// Whether control can go from the write in block `written` to one of `reads`
/// without entering `unwrap` again.
fn reaches_around(
    blocks: &[BasicBlock],
    written: BlockId,
    unwrap: BlockId,
    reads: &[(LocalId, BlockId)],
) -> bool {
    if written == unwrap {
        return true;
    }
    let mut pending = vec![written];
    let mut seen = HashSet::from([written]);
    while let Some(id) = pending.pop() {
        if reads.iter().any(|(_, block)| *block == id) {
            return true;
        }
        for next in blocks
            .get(id.index())
            .map_or_default(successors_with_yields)
        {
            if next != unwrap && seen.insert(next) {
                pending.push(next);
            }
        }
    }
    false
}

/// Performs `unwraps` in one body; true when there were any.
fn apply(locals: &mut Vec<LocalDecl>, blocks: &mut [BasicBlock], unwraps: &[Unwrap]) -> bool {
    let mut aliases = HashMap::new();
    let mut added = Vec::new();
    for unwrap in unwraps {
        let Some(declared) = unwrap
            .temps
            .first()
            .and_then(|temp| locals.get(temp.index()))
            .cloned()
        else {
            continue;
        };
        let Ok(index) = u32::try_from(locals.len()) else {
            continue;
        };
        let value = LocalId(index);
        locals.push(LocalDecl {
            kind: LocalKind::Temp,
            init: LocalInit::default(),
            ..declared
        });
        aliases.extend(unwrap.temps.iter().map(|temp| (*temp, value)));
        added.push((unwrap, value));
    }
    if added.is_empty() {
        return false;
    }
    for block in blocks.iter_mut() {
        block.statements.retain(|statement| {
            !statement
                .defs()
                .is_some_and(|dest| aliases.contains_key(&dest))
        });
    }
    rename_reads(blocks, &aliases);
    for (unwrap, value) in added {
        if let Some(block) = blocks.get_mut(unwrap.block.index()) {
            block.statements.insert(
                0,
                Statement::Assign {
                    dest: value,
                    value: Rvalue::Use(Operand::Copy(Place::Local(unwrap.optional))),
                },
            );
        }
    }
    true
}

/// Makes every read of a local in `aliases` a copy of the value it now is.
pub(super) fn rename_reads(blocks: &mut [BasicBlock], aliases: &HashMap<LocalId, LocalId>) {
    for block in blocks.iter_mut() {
        for statement in &mut block.statements {
            statement.reads_mut(|read| match read {
                ReadMut::Base(base) => rename(base, aliases),
                ReadMut::Operand(operand) => rename_operand(operand, aliases),
            });
        }
        if let Some(terminator) = &mut block.terminator {
            terminator.reads_mut(|operand| rename_operand(operand, aliases));
        }
    }
}

/// Replaces `local` by the value it now is.
fn rename(local: &mut LocalId, aliases: &HashMap<LocalId, LocalId>) {
    if let Some(value) = aliases.get(local) {
        *local = *value;
    }
}

/// [`rename`] everywhere `operand` reads. A whole read becomes a copy: the
/// temporary's last use is not the shared value's.
fn rename_operand(operand: &mut Operand, aliases: &HashMap<LocalId, LocalId>) {
    if let Some(value) = operand.local().and_then(|local| aliases.get(&local)) {
        *operand = Operand::Copy(Place::Local(*value));
        return;
    }
    let (Operand::Copy(place) | Operand::Move(place)) = operand else {
        return;
    };
    match place {
        Place::Local(_) => {}
        Place::Field { base, .. } => rename(base, aliases),
        Place::Index { base, index, .. } => {
            rename(base, aliases);
            rename_operand(index, aliases);
        }
        Place::Global { projection, .. } => {
            if let GlobalProjection::Index { index, .. } = projection {
                rename_operand(index, aliases);
            }
        }
    }
}
