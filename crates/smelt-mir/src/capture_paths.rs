//! Whether a variable can be assigned after a closure captured it.
//!
//! A closure reads a variable when it is called, so it may hold a copy only if
//! the variable keeps its value from there on. A closure made in a loop over a
//! variable declared outside it (`v = n; reads.push(() => v)`) reads what the
//! last iteration assigned, although the assignment stands before the closure:
//! it comes back around through the loop's back edge. A declaration inside the
//! loop starts the next iteration's own variable ([`Statement::StorageLive`]),
//! which the closure does not see. A Python function has one variable per name
//! and no such statement.
//!
//! `Captures` in `proofs/src` proves the rule (`docs/antt-proofs.md`).

use std::collections::HashSet;

use crate::{BasicBlock, BlockId, Edge, LocalId, Place, Statement, Terminator};

/// What a step does to the variable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// It gets a value.
    Assign,
    /// A new variable of the same name takes its place.
    Start,
}

/// What `statement` does to the variable `local`.
fn step(statement: &Statement, local: LocalId) -> Option<Step> {
    match statement {
        Statement::Assign { dest, .. } => (*dest == local).then_some(Step::Assign),
        Statement::AssignPlace {
            place: Place::Local(assigned),
            ..
        } => (*assigned == local).then_some(Step::Assign),
        Statement::StorageLive(started) => (*started == local).then_some(Step::Start),
        Statement::AssignPlace { .. } | Statement::DictEntryUpdate { .. } => None,
    }
}

/// The first of `statements` that does something to `local`.
fn first_step(statements: &[Statement], local: LocalId) -> Option<Step> {
    statements
        .iter()
        .find_map(|statement| step(statement, local))
}

/// What the way out of a block over `edge` does to `local`. A call's result is
/// assigned; an exception handler's variable is a new one each time.
fn edge_step(edge: &Edge, terminator: &Terminator, local: LocalId) -> Option<Step> {
    (edge.defines == Some(local)).then(|| {
        let caught = match terminator {
            Terminator::Call { unwind, .. } | Terminator::Await { unwind, .. } => unwind
                .is_some_and(|handler| {
                    handler.catch_block == edge.target && handler.exception_local == Some(local)
                }),
            Terminator::Goto(_)
            | Terminator::Switch { .. }
            | Terminator::Match { .. }
            | Terminator::Return(_)
            | Terminator::Throw(_) => false,
        };
        if caught { Step::Start } else { Step::Assign }
    })
}

/// Whether some path from a statement that `captures` the variable `local`
/// assigns it before it starts anew: the closure and the body then share a cell.
#[must_use]
pub fn reassigned_after(
    blocks: &[BasicBlock],
    local: LocalId,
    captures: impl Fn(&Statement) -> bool,
) -> bool {
    let mut pending: Vec<BlockId> = Vec::new();
    // Whether the variable is assigned from `statements` of `block` on, before
    // the next block; the blocks that then run are left in `reached`.
    let assigned = |block: &BasicBlock, statements: &[Statement], reached: &mut Vec<BlockId>| {
        if let Some(found) = first_step(statements, local) {
            return found == Step::Assign;
        }
        let Some(terminator) = &block.terminator else {
            return false;
        };
        terminator.edges().iter().any(|edge| {
            let found = edge_step(edge, terminator, local);
            if found.is_none() {
                reached.push(edge.target);
            }
            found == Some(Step::Assign)
        })
    };
    for block in blocks {
        for (at, _) in block
            .statements
            .iter()
            .enumerate()
            .filter(|(_, statement)| captures(statement))
        {
            // The capturing statement itself counts: `f = () => f()` assigns
            // `f` once the closure is made.
            let rest = block.statements.get(at..).unwrap_or_default();
            if assigned(block, rest, &mut pending) {
                return true;
            }
        }
    }
    let mut seen = HashSet::new();
    while let Some(next) = pending.pop() {
        if seen.insert(next)
            && let Some(block) = blocks.iter().find(|block| block.id == next)
            && assigned(block, &block.statements, &mut pending)
        {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    //! The shared cases of `proofs/cases/captures.json`, which `AnTT` runs on
    //! its model of the walk.

    use serde_json::Value;
    use smelt_hir::{FileId, Span};

    use super::reassigned_after;
    use crate::{BasicBlock, BlockId, Constant, LocalId, Operand, Rvalue, Statement, Terminator};

    /// The cases, as `AnTT` reads them.
    const CASES: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../proofs/cases/captures.json"
    ));

    /// The variable the cases are about.
    const VARIABLE: LocalId = LocalId(0);
    /// Where the closure is stored.
    const CLOSURE: LocalId = LocalId(1);
    /// Any other local.
    const OTHER: LocalId = LocalId(2);

    /// The items of an array of a case.
    fn items(value: &Value) -> Result<&[Value], String> {
        value
            .as_array()
            .map(Vec::as_slice)
            .ok_or_else(|| format!("{value} is not an array"))
    }

    /// A statement that assigns `dest`.
    fn assign(dest: LocalId) -> Statement {
        Statement::Assign {
            dest,
            value: Rvalue::Use(Operand::Const(Constant::Undefined)),
        }
    }

    /// Whether `statement` assigns `local`.
    fn assigns(statement: &Statement, local: LocalId) -> bool {
        matches!(statement, Statement::Assign { dest, .. } if *dest == local)
    }

    /// Block `position` of a case. `as_result` gives its last assignment of
    /// the variable, if it is the last step, to a terminator.
    fn block(position: usize, entry: &Value, as_result: bool) -> Result<BasicBlock, String> {
        let [steps, next] = items(entry)? else {
            return Err(format!("{entry} is not a block"));
        };
        let mut statements = items(steps)?
            .iter()
            .map(|step| match step.as_str() {
                Some("assign") => Ok(assign(VARIABLE)),
                Some("start") => Ok(Statement::StorageLive(VARIABLE)),
                Some("other") => Ok(assign(OTHER)),
                _ => Err(format!("{step} is not a step")),
            })
            .collect::<Result<Vec<_>, _>>()?;
        if position == 0 {
            statements.insert(0, assign(CLOSURE));
        }
        let targets = items(next)?
            .iter()
            .map(|id| {
                id.as_u64()
                    .and_then(|number| u32::try_from(number).ok())
                    .map(BlockId)
                    .ok_or_else(|| format!("{id} is not a block"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let value = || Operand::Const(Constant::Undefined);
        let terminator = match targets.as_slice() {
            [] => Terminator::Return(value()),
            [only]
                if as_result
                    && statements
                        .last()
                        .is_some_and(|last| assigns(last, VARIABLE)) =>
            {
                statements.pop();
                Terminator::Await {
                    future: value(),
                    dest: VARIABLE,
                    target: *only,
                    unwind: None,
                }
            }
            [only] => Terminator::Goto(*only),
            [then_block, else_block] => Terminator::Switch {
                cond: value(),
                then_block: *then_block,
                else_block: *else_block,
            },
            _ => return Err(format!("{next} has more than two blocks")),
        };
        Ok(BasicBlock {
            id: BlockId(u32::try_from(position).map_err(|error| error.to_string())?),
            statements,
            terminator: Some(terminator),
            method_walk: false,
            span: Span::new(FileId(0), 0, 0),
        })
    }

    #[test]
    fn the_walk_answers_the_shared_cases() -> Result<(), String> {
        let cases: Value = serde_json::from_str(CASES).map_err(|error| error.to_string())?;
        let mut wrong = Vec::new();
        for case in items(cases.get("cases").ok_or("no cases")?)? {
            for as_result in [false, true] {
                let blocks = items(&case["blocks"])?
                    .iter()
                    .enumerate()
                    .map(|(position, entry)| block(position, entry, as_result))
                    .collect::<Result<Vec<_>, _>>()?;
                let found = if reassigned_after(&blocks, VARIABLE, |made| assigns(made, CLOSURE)) {
                    "shared"
                } else {
                    "copied"
                };
                if Some(found) != case["answer"].as_str() {
                    wrong.push(format!("{}: {found}", case["name"]));
                }
            }
        }
        if wrong.is_empty() {
            Ok(())
        } else {
            Err(wrong.join("\n"))
        }
    }
}
