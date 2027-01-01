//! Check a value that may be absent once, at its first use as an object.
//!
//! JavaScript throws at each use of an absent value as an object, so lowering
//! checks every one ([`Rvalue::PresentValue`]). Past the first, the value is
//! there, and a hand-written port uses the one it checked:
//!
//! ```ts
//! function area(p: Size) {   // p: Option<Size>
//!   return p.w * p.h;        // let p = p.unwrap_or_else(..); p.w * p.h
//! }
//! ```
//!
//! A check of a local becomes the temporary of an earlier check of it that
//! every way there goes through. So does the conversion of an erased value to a
//! primitive (`const s = x as string`, read twice as text): it only looks at the
//! value. A conversion of a present value converts the local that was checked, so
//! `s.indexOf(a) + s.indexOf(b)` checks once and converts once.
//!
//! Requirements. Behaviour: the local holds one value for as long as it is
//! read (a parameter nothing assigns, or a local with one assignment, that no
//! closure writes), so both checks find the same value; and the earlier check
//! passed. A check inside a `try` is a call with an edge to its handler, not a
//! statement, so it is never the earlier one, and a statement that throws leaves
//! the function. Types: both temporaries have one type.

use std::collections::{HashMap, HashSet};

use smelt_hir::{TypeInterner, type_normalize::is_checked_at_once};

use super::Pass;
use super::proven_unwrap::rename_reads;
use super::shared_locals::SharedLocals;
use crate::flow_graph::FlowGraph;
use crate::{BlockId, LocalId, LocalInit, LocalKind, Mir, MirBody, Rvalue, Statement};

/// See the module docs. Runs once, before the fixpoint passes.
#[derive(Debug, Default)]
pub struct PresentOnce;

impl Pass for PresentOnce {
    fn run(&self, mir: &mut Mir) -> bool {
        let shared = SharedLocals::of(mir);
        let none = HashSet::new();
        let functions: Vec<_> = mir
            .functions
            .iter()
            .enumerate()
            .map(|(index, function)| {
                repeated(
                    function.as_mir_body(),
                    &mir.types,
                    shared.of_function(index).unwrap_or(&none),
                )
            })
            .collect();
        let closures: Vec<_> = mir
            .closures
            .iter()
            .enumerate()
            .map(|(index, closure)| {
                repeated(
                    closure.as_mir_body(),
                    &mir.types,
                    shared.of_closure(index).unwrap_or(&none),
                )
            })
            .collect();
        let mut changed = false;
        for (function, aliases) in mir.functions.iter_mut().zip(functions) {
            changed |= apply(&mut function.blocks, aliases);
        }
        for (closure, aliases) in mir.closures.iter_mut().zip(closures) {
            changed |= apply(&mut closure.blocks, aliases);
        }
        changed
    }
}

/// A check of a local: where it is, and the temporary it gives.
#[derive(Clone, Copy)]
struct Check {
    /// Its block.
    block: BlockId,
    /// Its place in the block.
    at: usize,
    /// The local that takes the present value.
    temp: LocalId,
    /// Whether it throws for an absent value; one that does not only converts it.
    throws: bool,
    /// The temporary of the check it converts the value of.
    through: Option<LocalId>,
}

/// The temporaries of the repeated checks of `body`, each with that of the check
/// it repeats.
fn repeated(
    body: MirBody<'_>,
    types: &TypeInterner,
    shared: &HashSet<LocalId>,
) -> HashMap<LocalId, LocalId> {
    let view = body.view();
    let mut checks: HashMap<LocalId, Vec<Check>> = HashMap::new();
    for block in body.blocks {
        // The present values of the block, each with the local it is the value of.
        let mut present: HashMap<LocalId, LocalId> = HashMap::new();
        for (at, statement) in block.statements.iter().enumerate() {
            let Statement::Assign { dest, value } = statement else {
                continue;
            };
            // A test for an object asks more than an earlier one for presence.
            let (read, throws) = if let Rvalue::PresentValue {
                value: read,
                message,
            } = value
                && message.searched.is_none()
            {
                (read, true)
            } else if let Rvalue::UnknownCast {
                value: read,
                target,
            } = value
                && is_checked_at_once(types, *target)
            {
                (read, false)
            } else {
                continue;
            };
            let Some(local) = read.local() else {
                continue;
            };
            let checked = present.get(&local).copied().filter(|_| !throws);
            if throws {
                present.insert(*dest, local);
            }
            checks
                .entry(checked.unwrap_or(local))
                .or_default()
                .push(Check {
                    block: block.id,
                    at,
                    temp: *dest,
                    throws,
                    through: checked.map(|_| local),
                });
        }
    }
    checks.retain(|local, found| found.len() > 1 && !shared.contains(local));
    if checks.is_empty() {
        return HashMap::new();
    }
    let counts = view.assignment_counts();
    let once =
        |local: LocalId, declared: usize| counts.get(&local).copied().unwrap_or(0) == declared;
    let dominators = FlowGraph::with_yields(body.blocks, body.entry.index()).dominators();
    let mut aliases = HashMap::new();
    for (local, mut found) in checks {
        let steady = view.local_decl(local).is_some_and(|decl| {
            decl.init == LocalInit::Definite
                && once(
                    local,
                    usize::from(!matches!(decl.kind, LocalKind::Param { .. })),
                )
        });
        if !steady {
            continue;
        }
        found.retain(|check| {
            view.is_temp(check.temp)
                && once(check.temp, 1)
                && check.through.is_none_or(|temp| once(temp, 1))
        });
        found.sort_by_key(|check| {
            let span = dominators.span(check.block.index());
            (span.map(|walk| walk.enter), check.at)
        });
        let mut first: Vec<Check> = Vec::new();
        for check in found {
            let earlier = first.iter().find(|earlier| {
                same_type(body, earlier.temp, check.temp)
                    && (earlier.throws || !check.throws)
                    && if earlier.block == check.block {
                        earlier.at < check.at
                    } else {
                        dominators.dominates(earlier.block.index(), check.block.index())
                    }
            });
            if let Some(kept) = earlier {
                aliases.insert(check.temp, kept.temp);
            } else {
                first.push(check);
            }
        }
    }
    aliases
}

/// Whether two locals have one type.
fn same_type(body: MirBody<'_>, one: LocalId, other: LocalId) -> bool {
    let ty = |local| body.view().local_decl(local).map(|decl| decl.ty);
    ty(one) == ty(other)
}

/// Removes the repeated checks and reads the earlier temporaries instead; true
/// when there were any.
fn apply(blocks: &mut [crate::BasicBlock], mut aliases: HashMap<LocalId, LocalId>) -> bool {
    if aliases.is_empty() {
        return false;
    }
    for block in blocks.iter_mut() {
        block.statements.retain(|statement| {
            !statement
                .defs()
                .is_some_and(|dest| aliases.contains_key(&dest))
        });
    }
    // The kept temporary's last use is no longer the one lowering marked.
    let kept: HashMap<_, _> = aliases.values().map(|&temp| (temp, temp)).collect();
    aliases.extend(kept);
    rename_reads(blocks, &aliases);
    true
}

#[cfg(test)]
#[expect(
    clippy::panic,
    reason = "a test source that does not lower is a broken test"
)]
mod tests {
    //! A repeated check is dropped only where the first one is sure to have
    //! passed. Each negative test is a shape that must keep both.

    use crate::{format_compact, lower_hir, opt, validate};
    use smelt_frontend_ts::{HirCtx, to_hir};
    use smelt_hir::FileId;

    /// The optimized MIR of `source`.
    fn optimized(source: &str) -> String {
        let mut ctx = HirCtx::new();
        to_hir(source, FileId(0), &mut ctx)
            .unwrap_or_else(|error| panic!("HIR lowering failed: {error:?}"));
        let mut mir =
            lower_hir(&ctx.krate).unwrap_or_else(|error| panic!("MIR lowering failed: {error:?}"));
        opt::optimize(&mut mir);
        let errors = validate(&mir);
        assert!(errors.is_empty(), "invalid MIR: {errors:?}");
        format_compact(&mir)
    }

    /// How many checks the optimized body of `f` keeps.
    fn checks(body: &str) -> usize {
        optimized(&format!(
            "interface Part {{ a: number; b: number }}\n\
             function f(p: Part | null | undefined, c: boolean): number {{ {body} }}"
        ))
        .matches(" = present ")
        .count()
    }

    /// Two uses in one block, and one in a branch after the first.
    #[test]
    fn a_later_use_reads_the_checked_value() {
        assert_eq!(checks("return p!.a * p!.b;"), 1);
        assert_eq!(
            checks("const a = p!.a; if (c) { return p!.b; } return a;"),
            1
        );
    }

    /// The first check is in a branch the second does not go through.
    #[test]
    fn a_use_the_first_does_not_lead_to_is_checked() {
        assert_eq!(
            checks("let a = 0; if (c) { a = p!.a; } return a + p!.b;"),
            2
        );
    }

    /// The parameter may be another value by the second use.
    #[test]
    fn an_assigned_parameter_is_checked_again() {
        assert_eq!(
            checks("const a = p!.a; if (c) { p = null; } return a + p!.b;"),
            2
        );
    }

    /// The second use runs because the first one, a call inside the `try`,
    /// threw.
    #[test]
    fn a_use_behind_a_catch_is_checked_again() {
        assert_eq!(
            checks("let a = 0; try { a = p!.a; } catch { a = 1; } return a + p!.b;"),
            1
        );
    }

    /// A `try` between the two that the first is not in changes nothing.
    #[test]
    fn a_use_after_a_try_reads_the_checked_value() {
        assert_eq!(
            checks(
                "let a = p!.a; try { a = JSON.parse('1').x; } catch { a = 1; } return a + p!.b;"
            ),
            1
        );
    }

    /// A cast to a primitive, repeated, is one presence check and one conversion.
    #[test]
    fn a_repeated_cast_is_converted_once() {
        let casts = |body: &str| {
            let text = optimized(&format!(
                "function f(p: unknown, c: boolean): number {{ {body} }}"
            ));
            (
                text.matches(" = present ").count(),
                text.matches(" = unknown_cast ").count(),
            )
        };
        let (first, second) = ("(p as string).indexOf('a')", "(p as string).indexOf('b')");
        assert_eq!(casts(&format!("return {first} + {second};")), (1, 1));
        // Handing it on converts without the check; the later use still checks.
        assert_eq!(
            casts(&format!(
                "const held: string[] = [p as string]; return held.length + {second};"
            )),
            (1, 1)
        );
        assert_eq!(
            casts(&format!(
                "let a = 0; if (c) {{ a = {first}; }} return a + {second};"
            )),
            (2, 2)
        );
        assert_eq!(
            casts(&format!(
                "const a = {first}; if (c) {{ p = 1; }} return a + {second};"
            )),
            (2, 2)
        );
    }
}
