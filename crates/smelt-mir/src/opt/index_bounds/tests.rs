//! Behavioral checks for [`super::CertifiedBounds`] on lowered TypeScript.
//!
//! Positive cases pin the reads a hand port would index directly (`!inb` in
//! the MIR text); negative controls pin reads that must stay total because a
//! run exists where the index is out of range, or the analysis cannot rule one
//! out (a call, a resize or an alias between the guard and the read, an
//! unproven `number` bound).

#![expect(
    clippy::panic,
    reason = "a lowering failure or a missing function is a failed test, reported with its MIR"
)]

use super::{BoundsReport, CertifiedBounds, LpSolver, certify};
use crate::{Mir, format_compact, lower_hir, opt, validate};
use smelt_frontend_ts::{HirCtx, to_hir};
use smelt_hir::FileId;
use smelt_optimization::arith::Rat;
use smelt_optimization::lp::{LpBackend, LpError, LpOutcome, LpProblem, ReferenceSimplex};

/// A buggy solver: the reference simplex with the sign of the first non-zero
/// multiplier of every answer flipped.
struct Corrupting(ReferenceSimplex);

impl LpBackend for Corrupting {
    fn name(&self) -> &'static str {
        "corrupting"
    }

    #[expect(
        clippy::arithmetic_side_effects,
        reason = "negating an exact rational cannot overflow"
    )]
    fn solve(&self, problem: &LpProblem) -> Result<LpOutcome, LpError> {
        let flip = |mut y: Vec<Rat>| {
            if let Some(entry) = y.iter_mut().find(|entry| !entry.is_zero()) {
                *entry = -entry.clone();
            }
            y
        };
        Ok(match self.0.solve(problem)? {
            LpOutcome::Optimal { x, y, value } => LpOutcome::Optimal {
                x,
                y: flip(y),
                value,
            },
            LpOutcome::Infeasible { y } => LpOutcome::Infeasible { y: flip(y) },
            unbounded @ LpOutcome::Unbounded { .. } => unbounded,
        })
    }
}

/// Lowers `source`, optimizes it, runs `pass` on it, and returns the text of
/// function `name` with the report.
fn analysed_with(
    source: &str,
    name: &str,
    pass: impl FnOnce(&mut Mir) -> BoundsReport,
) -> (String, BoundsReport) {
    let mut ctx = HirCtx::new();
    to_hir(source, FileId(0), &mut ctx)
        .unwrap_or_else(|error| panic!("HIR lowering failed: {error:?}"));
    let mut mir =
        lower_hir(&ctx.krate).unwrap_or_else(|error| panic!("MIR lowering failed: {error:?}"));
    opt::optimize(&mut mir);
    let report = pass(&mut mir);
    let errors = validate(&mir);
    assert!(errors.is_empty(), "invalid MIR: {errors:?}");
    let text = format_compact(&mir);
    let header = format!("fn {name} ");
    let body = text
        .split("\n\n")
        .find(|chunk| chunk.trim_start().starts_with(&header))
        .unwrap_or_else(|| panic!("no function {name} in:\n{text}"))
        .to_owned();
    (body, report)
}

/// [`analysed_with`] on the default (reference simplex) solver.
fn analysed(source: &str, name: &str) -> (String, BoundsReport) {
    analysed_with(source, name, |mir| CertifiedBounds::default().run(mir))
}

/// Asserts the function has exactly `expected` proven reads and no rejected certificate.
fn assert_proven(source: &str, name: &str, expected: usize) {
    let (body, report) = analysed(source, name);
    assert_eq!(body.matches("!inb").count(), expected, "{body}");
    assert_eq!(
        report.queries.rejected, 0,
        "a certificate was rejected: {report:?}"
    );
}

#[test]
fn canonical_forward_loop_is_in_bounds() {
    assert_proven(
        "function total(xs: number[]): number { let s = 0; for (let i = 0; i < xs.length; i++) { s += xs[i]; } return s; }\nconsole.log(total([1, 2]));\n",
        "total",
        1,
    );
}

#[test]
fn reverse_loop_is_in_bounds() {
    assert_proven(
        "function rev(xs: string[]): string { let out = \"\"; for (let i = xs.length - 1; i >= 0; i--) { out += xs[i]; } return out; }\nconsole.log(rev([\"a\", \"b\"]));\n",
        "rev",
        1,
    );
}

#[test]
fn hoisted_length_survives_pushes_to_another_confined_list() {
    assert_proven(
        "function copy(): string[] { const out: string[] = []; const row = [10, 20]; for (let i = 0, len = row.length; i < len; i++) { out.push(`${row[i]}`); } return out; }\nconsole.log(copy().join(','));\n",
        "copy",
        1,
    );
}

#[test]
fn offset_guard_proves_both_neighbours() {
    assert_proven(
        "function pairs(xs: number[]): number { let t = 0; for (let i = 0; i + 1 < xs.length; i++) { t += xs[i] * xs[i + 1]; } return t; }\nconsole.log(pairs([1, 2, 3]));\n",
        "pairs",
        2,
    );
}

#[test]
fn the_paper_solver_proves_the_same_reads() {
    let source = "function total(xs: number[]): number { let s = 0; for (let i = 0; i < xs.length; i++) { s += xs[i]; } return s; }\nconsole.log(total([1, 2]));\n";
    let (reference, _) = analysed(source, "total");
    let (paper, report) = analysed_with(source, "total", |mir| {
        CertifiedBounds::with_solver(LpSolver::Paper).run(mir)
    });
    assert_eq!(reference, paper);
    assert_eq!(report.queries.rejected, 0, "{report:?}");
}

/// Negative control: `i <= xs.length` lets `i` reach the length.
#[test]
fn inclusive_length_bound_stays_total() {
    assert_proven(
        "function over(xs: number[]): number { let s = 0; for (let i = 0; i <= xs.length; i++) { s += xs[i]; } return s; }\nconsole.log(over([1, 2]));\n",
        "over",
        0,
    );
}

/// Negative control: a callback between the guard and the read may shrink the list.
#[test]
fn callback_between_guard_and_read_stays_total() {
    assert_proven(
        "function run(xs: number[], f: () => void): number { let s = 0; for (let i = 0; i < xs.length; i++) { f(); s += xs[i]; } return s; }\nconst data = [1, 2, 3];\nconsole.log(run(data, () => { data.pop(); }));\n",
        "run",
        0,
    );
}

/// Negative control: truncating through `length` between the guard and the read.
#[test]
fn length_assignment_stays_total() {
    assert_proven(
        "function cut(xs: number[]): number { let s = 0; for (let i = 0; i < xs.length; i++) { xs.length = 0; s += xs[i]; } return s; }\nconsole.log(cut([1, 2]));\n",
        "cut",
        0,
    );
}

/// Negative control: an alias of the list shrinks it.
#[test]
fn alias_pop_stays_total() {
    assert_proven(
        "function alias(xs: number[]): number { const ys = xs; let s = 0; for (let i = 0; i < xs.length; i++) { ys.pop(); s += xs[i]; } return s; }\nconsole.log(alias([1, 2, 3]));\n",
        "alias",
        0,
    );
}

/// Negative control: a getter read between the guard and the read may mutate.
#[test]
fn mutating_getter_stays_total() {
    assert_proven(
        "class Box { constructor(public xs: number[]) {} get drop(): number { this.xs.pop(); return 0; } }\nfunction get(b: Box, xs: number[]): number { let s = 0; for (let i = 0; i < xs.length; i++) { s += b.drop; s += xs[i]; } return s; }\nconst data = [1, 2, 3];\nconsole.log(get(new Box(data), data));\n",
        "get",
        0,
    );
}

/// Negative control: a `number` bound (here `2.5`) is not an integer, so no
/// strict-to-non-strict step is taken and nothing relates it to the length.
#[test]
fn unproven_number_bound_stays_total() {
    assert_proven(
        "function upTo(xs: number[], n: number): number { let s = 0; for (let i = 0; i < n; i++) { s += xs[i]; } return s; }\nconsole.log(upTo([1, 2], 2.5));\n",
        "up_to",
        0,
    );
}

/// Planted defect, kept as a test: a solver whose multipliers are corrupted
/// (one sign flipped) has every certificate rejected, so nothing is marked.
#[test]
fn corrupted_certificates_are_rejected() {
    let source = "function total(xs: number[]): number { let s = 0; for (let i = 0; i < xs.length; i++) { s += xs[i]; } return s; }\nconsole.log(total([1, 2]));\n";
    let (body, report) = analysed_with(source, "total", |mir| {
        certify(mir, &Corrupting(ReferenceSimplex::new()))
    });
    assert_eq!(body.matches("!inb").count(), 0, "{body}");
    assert!(report.queries.rejected > 0, "{report:?}");
}

/// Negative control: a direct call between the guard and the read shrinks the
/// list through a module binding the call never names. Only the rule that a
/// call forgets every non-confined length rules the read out.
#[test]
fn static_call_between_guard_and_read_stays_total() {
    assert_proven(
        "const data: number[] = [1, 2, 3, 4];\nfunction shrink(): void { data.pop(); data.pop(); }\nfunction walk(xs: number[]): number { let s = 0; for (let i = 0; i < xs.length; i++) { shrink(); s += xs[i]; } return s; }\nconsole.log(walk(data));\n",
        "walk",
        0,
    );
}
