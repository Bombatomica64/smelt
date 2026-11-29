//! Certified in-bounds list reads (opt-in: `[build] certified-bounds`).
//!
//! A hand port of `for (let i = 0; i < xs.length; i++) s += xs[i]` writes
//! `xs[i]`, not `xs.get(i).cloned().unwrap_or(undefined)`: the loop proves the
//! index in range. This pass makes that proof mechanically, and only accepts
//! it with a certificate an independent checker re-verifies.
//!
//! # Requirements
//!
//! * **Behavioral.** A list read is marked [`crate::IndexBounds::ProvenInBounds`]
//!   only when, on every run reaching it, its index is an integer with
//!   `0 <= index <= len(list) - 1`. There `Vec::get(i).cloned().unwrap_or_else(missing)`
//!   and `vec[i].clone()` return the same value (an in-range hole is the hole
//!   value both ways), so program output is identical with the flag on and off.
//!   Codegen keeps Rust's own bounds check (`[]`, never `get_unchecked`): a
//!   wrong fact would panic, never read a wrong value or cause UB.
//! * **Type preservation.** No type changes: element types, `FixedInt` widths
//!   and every erasure are untouched; only the read's spelling changes.
//!
//! # How a fact is proven
//!
//! 1. Variables ([`transfer`]): `FixedInt` locals (`IntegerRange` proved them
//!    integers in `[-2^53, 2^53]`) and one length per list local.
//! 2. A forward dataflow ([`flow`]) carries a conjunction of linear rows
//!    ([`rows`]) per program point: definitions become equalities, guards on
//!    integer comparisons become rows on their edges (`a < b` as
//!    `a - b <= -1`, valid because both sides are integers), and any step that
//!    may run source code or resize a list projects the affected lengths out.
//!    Merges keep the rows every incoming state implies; loop heads run Houdini
//!    over the rows seen on first entry.
//! 3. At each list read `xs[i]` with an integer `i`, two implications are
//!    asked: `state => -i <= 0` and `state => i - L_xs <= -1`.
//! 4. Every implication the analysis relies on (merges, loop heads, sites) is
//!    answered by an untrusted LP solver and used only after the standalone
//!    checker of `smelt-optimization` verifies its Farkas multipliers
//!    ([`oracle`]). The trusted base is the row translation, the kill rules and
//!    that checker.
//!
//! # What is not handled (left `Total`)
//!
//! Python bodies, generators, string reads, stores (`xs[i] = v`), reads with a
//! `number` (unproven) or constant index, `Math.floor` midpoints and
//! multiplications (not integer forms `IntegerRange` proves), and any read
//! inside a fused dictionary update.

mod flow;
mod oracle;
mod rows;
mod transfer;

#[cfg(test)]
mod tests;

use std::collections::HashSet;

pub use oracle::{Certificate, LpSolver, QueryStats};

use self::flow::Flow;
use self::oracle::{Axioms, Oracle};
use self::transfer::Vars;
use crate::list_escape::{BodyKey, ListLocalClass, analyze_list_escapes};
use crate::{BasicBlock, BlockId, LocalDecl, LocalId, Mir};
use smelt_hir::{Language, TypeInterner};

/// The certified in-bounds pass; see the module documentation.
#[derive(Debug, Clone, Copy, Default)]
pub struct CertifiedBounds {
    /// The untrusted solver answering the implication queries.
    solver: LpSolver,
    /// Test hook: corrupt every solver answer (a planted solver bug).
    #[cfg(test)]
    corrupt: bool,
}

/// One proven read, with the certificates of its two bounds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProvenRead {
    /// The function or closure holding the read.
    pub body: String,
    /// Block index.
    pub block: usize,
    /// Statement index, or `None` for the block's terminator.
    pub statement: Option<usize>,
    /// `0 <= index`.
    pub lower: Certificate,
    /// `index <= len - 1`.
    pub upper: Certificate,
}

/// What one run of the pass found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoundsReport {
    /// List reads with an integer index (the candidates).
    pub sites: usize,
    /// Every read proven in bounds.
    pub proven: Vec<ProvenRead>,
    /// Bodies whose fixpoint did not converge (nothing marked in them).
    pub bodies_given_up: usize,
    /// LP counts, sizes and timings.
    pub queries: QueryStats,
}

impl CertifiedBounds {
    /// The pass answering queries with `solver`.
    #[must_use]
    pub const fn with_solver(solver: LpSolver) -> Self {
        Self {
            solver,
            #[cfg(test)]
            corrupt: false,
        }
    }

    /// The default pass over a solver whose every answer is corrupted.
    #[cfg(test)]
    const fn corrupting() -> Self {
        Self {
            solver: LpSolver::Reference,
            corrupt: true,
        }
    }

    /// Marks every provably in-bounds list read of every TypeScript body.
    pub fn run(self, mir: &mut Mir) -> BoundsReport {
        let escapes = analyze_list_escapes(mir);
        let confined_of = |key: BodyKey| -> HashSet<LocalId> {
            escapes
                .iter()
                .find(|body| body.key == key)
                .map(|body| {
                    body.locals
                        .iter()
                        .filter(|fact| {
                            matches!(
                                fact.class,
                                ListLocalClass::LocalImmutable | ListLocalClass::LocalMutated
                            )
                        })
                        .map(|fact| fact.local)
                        .collect()
                })
                .unwrap_or_default()
        };
        let names: Vec<String> = mir
            .functions
            .iter()
            .map(|function| mir.symbols.get(function.name).unwrap_or("<unknown>").to_owned())
            .collect();
        let mut report = BoundsReport::default();
        let Mir {
            functions,
            closures,
            types,
            ..
        } = mir;
        for (function, name) in functions.iter_mut().zip(names) {
            if function.is_generator || function.language != Language::TypeScript {
                continue;
            }
            let body = Body {
                name,
                locals: &function.locals,
                entry: function.entry,
                confined: confined_of(BodyKey::Function(function.id)),
            };
            self.run_body(&body, &mut function.blocks, types, &mut report);
        }
        for closure in closures.iter_mut() {
            if closure.is_generator || closure.language != Language::TypeScript {
                continue;
            }
            let body = Body {
                name: format!("<closure #{}>", closure.id.0),
                locals: &closure.locals,
                entry: closure.entry,
                confined: confined_of(BodyKey::Closure(closure.id)),
            };
            self.run_body(&body, &mut closure.blocks, types, &mut report);
        }
        report
    }

    /// Analyses and marks one body.
    fn run_body(
        self,
        body: &Body<'_>,
        blocks: &mut [BasicBlock],
        types: &TypeInterner,
        report: &mut BoundsReport,
    ) {
        let mut axioms = Axioms::default();
        let vars = Vars::new(body.locals, types, body.confined.clone(), &mut axioms);
        if vars.is_empty() {
            return;
        }
        let mut oracle = Oracle::new(self.solver, &axioms);
        #[cfg(test)]
        {
            oracle.corrupt = self.corrupt;
        }
        let outcome = Flow::new(blocks, &vars, &mut oracle).run(body.entry);
        merge_stats(&mut report.queries, &oracle.stats);
        report.sites = report.sites.saturating_add(outcome.sites);
        report.bodies_given_up = report.bodies_given_up.saturating_add(usize::from(outcome.gave_up));
        flow::mark(blocks, &outcome.proven);
        report.proven.extend(outcome.proven.into_iter().map(|fact| ProvenRead {
            body: body.name.clone(),
            block: fact.key.position.block,
            statement: fact.key.position.statement,
            lower: fact.lower,
            upper: fact.upper,
        }));
    }
}

/// The parts of a function or closure the pass reads.
struct Body<'body> {
    /// Name for the report.
    name: String,
    /// Local declarations.
    locals: &'body [LocalDecl],
    /// Entry block.
    entry: BlockId,
    /// Lists only reachable through their own name (`list_escape`).
    confined: HashSet<LocalId>,
}

/// Adds one body's query counters to the run's.
fn merge_stats(total: &mut QueryStats, body: &QueryStats) {
    total.lps = total.lps.saturating_add(body.lps);
    total.max_rows = total.max_rows.max(body.max_rows);
    total.max_columns = total.max_columns.max(body.max_columns);
    total.certified = total.certified.saturating_add(body.certified);
    total.rejected = total.rejected.saturating_add(body.rejected);
    total.solver_errors = total.solver_errors.saturating_add(body.solver_errors);
    total.solve_time = total.solve_time.saturating_add(body.solve_time);
    total.check_time = total.check_time.saturating_add(body.check_time);
}
