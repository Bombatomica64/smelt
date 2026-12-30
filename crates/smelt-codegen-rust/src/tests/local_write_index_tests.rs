//! The precomputed per-function write index (`LocalWriteIndex`) must answer
//! exactly what the per-local, per-block scans it replaced answered.
//!
//! The index exists for compile-time scaling (see `compile_scaling.rs`); a
//! difference from the reference would silently change which bindings are
//! emitted `mut`, so the CFG half is checked block by block here and the
//! emitted text of the whole example corpus is checked by its goldens.

use std::collections::HashSet;

use super::*;
use crate::emitter::{EmitContext, FunctionEmitter};

/// Programs with every repeating shape: plain loops, nested loops, a loop
/// exited by `return`/`break`/`throw`, `try` inside a loop, `continue` in
/// a nested loop, a do-while, and straight-line code after a loop.
const SHAPES: &str = r"
export function shapes(items: number[], limit: number): number {
  let total = 0;
  for (const item of items) {
    if (item > limit) {
      break;
    }
    total += item;
  }
  for (let i = 0; i < 3; i++) {
    for (let j = 0; j < 3; j++) {
      if (j === i) {
        continue;
      }
      total += j;
    }
  }
  let k = 0;
  do {
    k += 1;
    try {
      if (k === 2) {
        throw new Error('two');
      }
    } catch (error) {
      total -= 1;
    }
  } while (k < 4);
  while (true) {
    if (total > 10) {
      return total;
    }
    total += 5;
  }
}
export function straight(a: number): number {
  const b = a + 1;
  const c = b * 2;
  return c - a;
}
";

/// The optimized MIR of [`SHAPES`].
fn shapes() -> Mir {
    let mut ctx = HirCtx::new();
    if let Err(error) = to_hir(SHAPES, FileId(0), &mut ctx) {
        panic!("HIR: {error:?}");
    }
    let Ok(mut mir) = smelt_mir::lower_hir(&ctx.krate) else {
        panic!("MIR lowering failed");
    };
    smelt_mir::opt::optimize(&mut mir);
    mir
}

/// Whether a path from `block` writes `local` when it is `assigned`: every path
/// of `function` walked for one local.
fn writes_again(
    function: &smelt_mir::MirFunction,
    local: smelt_mir::LocalId,
    block: smelt_mir::BlockId,
    mut assigned: bool,
    seen: &mut HashSet<(smelt_mir::BlockId, bool)>,
) -> bool {
    let Some(body) = function.blocks.get(block.index()) else {
        panic!("no block {block:?}");
    };
    if !seen.insert((block, assigned)) {
        return false;
    }
    for statement in &body.statements {
        let written = match statement {
            smelt_mir::Statement::Assign { dest, .. } => Some(*dest),
            smelt_mir::Statement::AssignPlace {
                place: smelt_mir::Place::Local(written),
                ..
            } => Some(*written),
            smelt_mir::Statement::DictEntryUpdate { current, .. } => Some(*current),
            smelt_mir::Statement::AssignPlace { .. } | smelt_mir::Statement::StorageLive(_) => None,
        };
        if written == Some(local) {
            if assigned {
                return true;
            }
            assigned = true;
        }
    }
    body.terminator
        .iter()
        .flat_map(smelt_mir::Terminator::successors)
        .any(|next| writes_again(function, local, next, assigned, seen))
}

#[test]
fn the_locals_assigned_again_are_those_a_walk_of_every_path_finds() {
    let mir = shapes();
    let Ok(context) = EmitContext::new(&mir) else {
        panic!("emit context");
    };
    let mut again = 0_usize;
    let mut once = 0_usize;
    for function in &mir.functions {
        let Ok(emitter) = FunctionEmitter::new(&mir, &context, function) else {
            panic!("function emitter");
        };
        let found = emitter.assigned_again();
        for id in 0..function.locals.len() {
            let local = smelt_mir::LocalId(u32::try_from(id).unwrap_or(u32::MAX));
            let is_param = function.params.contains(&local);
            let mut seen = HashSet::new();
            let expected = writes_again(function, local, function.entry, is_param, &mut seen);
            assert_eq!(found.contains(&local), expected, "{local:?}");
            if expected {
                again += 1_usize;
            } else {
                once += 1_usize;
            }
        }
    }
    assert!(again > 0_usize && once > 0_usize, "{again} and {once}");
}

#[test]
fn repeat_reachable_matches_per_block_reference() {
    let mir = shapes();
    let Ok(context) = EmitContext::new(&mir) else {
        panic!("emit context");
    };
    let mut repeating_functions = 0_usize;
    for function in &mir.functions {
        let Ok(emitter) = FunctionEmitter::new(&mir, &context, function) else {
            panic!("function emitter");
        };
        let (indexed, reference) = emitter.repeat_reachable_against_reference();
        assert_eq!(indexed, reference, "function {:?}", function.id);
        if !reference.is_empty() {
            repeating_functions += 1_usize;
        }
    }
    // The fixture must actually exercise cycles, or the comparison is vacuous.
    assert!(
        repeating_functions > 0_usize,
        "no function had a repeating region"
    );
}
