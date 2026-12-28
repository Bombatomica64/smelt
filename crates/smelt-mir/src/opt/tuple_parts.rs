//! Tuples that are only taken apart again become their parts.
//!
//! `for (const [i, x] of xs.entries())` pairs each position with its element,
//! and the first thing the body does is to read both back. A hand port writes no
//! tuple: `for (i, x) in ..`. So a local that is only ever given a new tuple, and
//! only ever read one part at a time, is replaced by one local per part.
//!
//! # Correctness
//!
//! Each part is still evaluated where the tuple was built, in order, and held
//! until the next one is built, so a read finds what it found in the tuple. A part
//! that is never read is a plain local or constant, and is dropped. Any
//! other use of the local (a whole read, a write to a part, a capture) sees the
//! tuple itself, and leaves it alone.
//!
//! Only JavaScript bodies are rewritten: a Python loop binds the parts of a pair
//! straight from what it walks.

use std::collections::{HashMap, HashSet};

use smelt_hir::{Language, Type, TypeInterner};

use super::Pass;
use crate::{
    BasicBlock, Callee, LocalDecl, LocalId, LocalInit, LocalKind, Mir, Operand, Place, Rvalue,
    Statement, Terminator,
};

/// Replaces tuples that are only built and taken apart by their parts.
#[derive(Debug, Default)]
pub struct TupleParts;

impl Pass for TupleParts {
    fn run(&self, mir: &mut Mir) -> bool {
        let types = &mir.types;
        let none = HashSet::new();
        let mut changed = false;
        for function in &mut mir.functions {
            if function.language == Language::TypeScript {
                changed |= run_body(&mut function.locals, &mut function.blocks, &none, types);
            }
        }
        for closure in &mut mir.closures {
            if closure.language == Language::TypeScript {
                let captured = closure
                    .captures
                    .iter()
                    .filter_map(|capture| capture.target_local)
                    .collect();
                changed |= run_body(&mut closure.locals, &mut closure.blocks, &captured, types);
            }
        }
        changed
    }
}

/// A tuple that a statement builds.
struct Built<'body> {
    /// The local it goes to.
    tuple: LocalId,
    /// Its parts.
    parts: &'body [Operand],
}

/// The tuple a statement builds.
fn built(statement: &Statement) -> Option<Built<'_>> {
    if let Statement::Assign {
        dest,
        value: Rvalue::Tuple(parts),
    } = statement
    {
        Some(Built {
            tuple: *dest,
            parts,
        })
    } else {
        None
    }
}

/// The local and the position of the one part that `value` reads.
fn part_read(value: &Rvalue) -> Option<(LocalId, usize)> {
    if let Rvalue::TupleIndex { tuple, index } = value {
        Some((tuple.local()?, *index))
    } else {
        None
    }
}

/// The parts of each tuple that a body reads.
type ReadParts = HashMap<LocalId, HashSet<usize>>;

/// The local that holds each part of a tuple, if the part is read.
type PartLocals = Vec<Option<LocalId>>;

/// The locals of a body that are only built and taken apart, with the parts that
/// are read.
fn taken_apart(
    locals: &[LocalDecl],
    blocks: &[BasicBlock],
    captured: &HashSet<LocalId>,
) -> ReadParts {
    let mut parts: ReadParts = blocks
        .iter()
        .flat_map(|block| &block.statements)
        .filter_map(built)
        .map(|made| (made.tuple, HashSet::new()))
        .filter(|(local, _)| {
            !captured.contains(local)
                && locals.get(local.index()).is_some_and(|decl| {
                    decl.init == LocalInit::Definite
                        && !matches!(decl.kind, LocalKind::Param { .. })
                })
        })
        .collect();
    for block in blocks {
        for statement in &block.statements {
            if let Some(made) = built(statement)
                && !made
                    .parts
                    .iter()
                    .all(|part| matches!(part, Operand::Const(_)) || part.local().is_some())
            {
                parts.remove(&made.tuple);
            }
            if let Some((local, index)) = statement.value().and_then(part_read) {
                if let Some(read) = parts.get_mut(&local) {
                    read.insert(index);
                }
            } else {
                statement.read_locals(|local| {
                    parts.remove(&local);
                });
            }
            let other = if let Statement::StorageLive(local) = statement {
                Some(*local)
            } else if built(statement).is_none() {
                statement.defs()
            } else {
                None
            };
            if let Some(local) = other {
                parts.remove(&local);
            }
        }
        if let Some(terminator) = &block.terminator {
            let mut other = |local: LocalId| {
                parts.remove(&local);
            };
            terminator.read_locals(&mut other);
            if let Terminator::Call {
                callee: Callee::Op(op, _),
                ..
            } = terminator
            {
                op.read_locals(&mut other);
            }
            terminator.defs().into_iter().for_each(other);
        }
    }
    parts
}

/// Rewrites one body. `captured` are the locals a closure body shares with the
/// body that built it.
fn run_body(
    locals: &mut Vec<LocalDecl>,
    blocks: &mut [BasicBlock],
    captured: &HashSet<LocalId>,
    types: &TypeInterner,
) -> bool {
    let apart = taken_apart(locals, blocks, captured);
    let mut tuples: Vec<LocalId> = apart.keys().copied().collect();
    tuples.sort_unstable();
    let mut held: HashMap<LocalId, PartLocals> = HashMap::new();
    for tuple in tuples {
        let (Some(read), Some(decl)) = (apart.get(&tuple), locals.get(tuple.index()).cloned())
        else {
            continue;
        };
        let Some(Type::Tuple(part_types)) = types.get(decl.ty) else {
            continue;
        };
        if !read.iter().all(|index| *index < part_types.len()) {
            continue;
        }
        let mut own = Vec::with_capacity(part_types.len());
        for (index, ty) in part_types.iter().enumerate() {
            own.push(if read.contains(&index) {
                let Ok(next) = u32::try_from(locals.len()) else {
                    return false;
                };
                locals.push(LocalDecl {
                    ty: *ty,
                    kind: LocalKind::Temp,
                    ..decl.clone()
                });
                Some(LocalId(next))
            } else {
                None
            });
        }
        held.insert(tuple, own);
    }
    for block in blocks {
        for mut statement in std::mem::take(&mut block.statements) {
            if let Some(Built { tuple, parts }) = built(&statement)
                && let Some(own) = held.get(&tuple)
            {
                let kept = own.iter().zip(parts).filter_map(|(part, operand)| {
                    Some(Statement::Assign {
                        dest: (*part)?,
                        value: Rvalue::Use(operand.clone()),
                    })
                });
                block.statements.extend(kept);
                continue;
            }
            if let Some(value) = statement.value_mut()
                && let Some((tuple, index)) = part_read(value)
                && let Some(Some(part)) = held.get(&tuple).and_then(|own| own.get(index))
            {
                *value = Rvalue::Use(Operand::Copy(Place::Local(*part)));
            }
            block.statements.push(statement);
        }
    }
    !held.is_empty()
}

#[cfg(test)]
mod tests {
    use crate::format_compact;
    use crate::opt::testing;

    /// The optimized MIR of a function over `xs` that runs `statements`.
    fn optimized(statements: &str) -> String {
        format_compact(&testing::optimized(&format!(
            "export function f(xs: number[], n: number): unknown {{ {statements} }}\n"
        )))
    }

    /// Whether the MIR builds a tuple.
    fn builds_tuple(output: &str) -> bool {
        output.lines().any(|line| line.contains(" = ("))
    }

    #[test]
    fn pair_that_is_taken_apart_is_not_built() {
        let output =
            optimized("let s = 0; for (const [i, x] of xs.entries()) { s += i * x; } return s;");
        assert!(!builds_tuple(&output), "{output}");
    }

    #[test]
    fn pair_with_another_use_is_built() {
        for statements in [
            "const out: [number, number][] = []; for (const pair of xs.entries()) { out.push(pair); } return out;",
            "const out: (() => number)[] = []; for (const pair of xs.entries()) { out.push(() => pair[0]); } return out;",
            "let s = 0; for (const pair of xs.entries()) { pair[0] += 0.5; s += pair[0]; } return s;",
        ] {
            let output = optimized(statements);
            assert!(builds_tuple(&output), "{statements}\n{output}");
        }
    }
}
