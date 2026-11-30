# Strongly polynomial LP mission — Smelt-side status (stopped after the crate)

Paused Sun 29 Nov 2026 13:00 Europe/Rome; resumed Mon 30 Nov 2026 (Lorenzo lifted the pause) to land the crate.
Lorenzo then stopped Smelt work after PR #608: `--certified-bounds` is rebased and ready on
`splp/land-certified-bounds` but has NO PR and is NOT merged. Merged on `main`: PR #600 and PR #608.

Upstream pin: openai/math `3344da59991ed94f9ba711217b29c1d760badfa6` (paper LaTeX + Lean). No corrections upstream
or on the community-revised page as of the pause.

## Landed
| What | Where |
|---|---|
| `crates/smelt-optimization` (experimental library, no default-pipeline dependent, default output unchanged): crate + audit + fixes F1–F7, Zwick–Paterson citation fixed (below), `cargo fmt`, ci-gates path fix | PR #608, squash `d25d00516` on `main` (30 Nov 2026). Full `cargo test` 3871 passed / 0 failed; clippy ratchet 0 deny, 1616 warn = baseline; source rules, deslop ok; CI 16/16 green |
| JS `xs[k]` with fractional / NaN / ±Inf / >2^53 key read a real element (truncating `as i64`); `?.[]` and `any` reads counted `-1` from the end | PR #600, squash `6b41ddecf` on `main` (example `206_fractional_index_is_a_property_key`, node-matched) |

## Pushed, not merged (need review)
| Branch | Head | Content | State |
|---|---|---|---|
| `splp/land-certified-bounds` | `ed2563f44` | `--certified-bounds` rebased on the #608 crate, ready to land (see below) | NO PR (Lorenzo: stop after #608) |
| `splp/optimization-crate` | `101282cbe` | `crates/smelt-optimization`: exact rational LP (`PaperBackend` = Theorem 1 reductions with a labelled reference side solver; `ReferenceSimplex`), certificates + standalone checker, games, tropical (Cor 12), Thm 8 fixed point, bench | clippy ratchet + source rules green; 87 shared vectors pass |
| `splp/optimization-audit` | `dfbf041ab` | independent audit tests (`tests/audit.rs`, `testdata/audit/FINDINGS.md`): 223 LPs vs Python reference agree; game checker not a trust gate | verdict sound-with-caveats |
| `splp/optimization-fixes` | `b2673bfcb` | crate + audit + fixes F1–F7 (game checker dispatches on the instance objective, λ∈(0,1), arena validation, rejection tests; Zwick–Paterson discount bound for deterministic mean payoff) | superseded by #608; ZP bound verified (below) |
| `splp/certified-bounds` | `6b5088fd6` | opt-in `--certified-bounds`: MIR pass `opt/index_bounds`, LP-certified `0 <= i < len` facts re-checked by `check_implication` before use; `Place::Index { bounds }`; checked `xs[i]` emission; `docs/certified-bounds.md` | see below |
| `t3/strongly-polynomial-lp-integration` (this worktree) | — | this file + `docs/research/strongly-polynomial-lp/` (math audit, proof scope, algorithm specs, conventions, 87 test vectors, Python reference solver/checker, analysis design) | docs only |

### Zwick–Paterson bound verdict (checked 30 Nov against TCS 158 (1996) 343–359, §5)
Threshold right, citation wrong. Theorem 5.2 is a VALUE bound, `v − 2n(1−λ)W ≤ v(λ) ≤ v + 2n(1−λ)W` (discounted value
normalised `(1−λ)Σλ^i w_i`), and the remark after it picks `λ = 1 − 1/(4n³W)` (v recovered by rounding). The code had
"Thm 2.5" and claimed strategy optimality directly. In #608 the doc comment (`games/solve.rs`) cites Theorem 5.2 and derives
strategy optimality (5.2 on the σ-restricted arena: `|v_σ − v| ≤ 4n(1−λ)W < 1/n²`, distinct cycle means differ ≥ 1/n²); the
cap keeps a ×16 margin (strict for every n); cap value unchanged; new unit test `2^-cap ≤ 1/(64 n³ W)`.

### `splp/land-certified-bounds` (ready, not landed) — done on 30 Nov
- Rebased (cherry-picked) onto the #608 crate branch; clean.
- Example renumbered `204_certified_in_bounds` → `207_certified_in_bounds`; goldens regenerated: `expected.hir` path
  header, and `expected.rs`/`expected.certified.rs` pick up main's #600 fractional-index rule in the one flag-off read;
  MIR goldens unchanged. Flag on: harness passes (same stdout), and `node --experimental-strip-types input.ts` matches.
- deslop field-leaks fixed: `corrupt` removed (the oracle borrows any `&dyn LpBackend`; `LpSolver::backend()` builds
  real ones; the planted-defect test injects a `Corrupting` decorator in `tests.rs`); `stats` getter and `merge_stats`
  removed (the oracle writes into the run's `QueryStats` ledger). `deslop-please smelt-mir`: the 2 findings gone; the 5
  remaining errors are identical on `origin/main`.
- Flag off byte-identical: no existing golden/fixture modified vs base (only 207 added + README note); full harness green.
- `cargo fmt`; clippy ratchet 0 deny, 1616 warn = baseline; source rules ok; index_bounds tests 16/16; full `cargo test`
  3887 passed / 0 failed (on `ed2563f44`, base = #608 head before its last ci-gates commit).
- Remaining to land: rebase on `main` (picks up #608's `./`-path audit fix; check example 207 is still the highest number),
  re-run full clippy ratchet / `cargo test`, open PR (draft body: what / deslop / flag-off evidence / flag-on), CI, merge.
  No corpus regenerates with the flag off, so no typedness / SmeltUnknown delta. The corpus measurements below were taken
  on the research base and not re-measured.

### `splp/certified-bounds` evidence and open items (research branch)
- Flag off: 181/181 goldens byte-identical. Flag on: 73/77 integer-index list reads proven in bounds (4 unproven = 3
  negative controls + a correctly refused field re-read); all 44 changed programs print their expected stdout.
- 355 LPs (largest 21×5), 0 certificates rejected; `mir.index_bounds` 0.67 s over the corpus vs 6.6–8.4 s `mir.optimize`.
- Runtime: no measurable gain on an index-heavy micro-benchmark (283 vs 285 ms median). The value is precise code, not speed.
- Planted defects caught: call-invalidation removed, closure calls as harmless, checker skipping `y >= 0`, corrupted certificates.
- Not covered: string reads, element stores, constant indices (plain folding, no LP), `Math.floor` midpoints, `2*i+1`, Python.

## Decisions (Lorenzo, 29 Nov)
1. LANDING APPROVED, after the pause (Fri 4 Dec 17:00+): fix remaining issues, then land on main as experimental features
   behind a flag, off by default, default output byte-identical. Order: `splp/optimization-fixes` first, then
   `splp/certified-bounds`. Scheduled resume task: Fri 4 Dec 17:05 Europe/Rome in this thread.
2. `s[10]` past the end of a `string` gives `""` instead of `undefined` (pre-existing): NOT decided — leave it.

## Findings worth keeping (details in docs/research/strongly-polynomial-lp/)
- The paper's price search / calibration / compression are galactic (≥ 2^76 probes at N = 1; ~10^19-bit compression
  coefficients at N = 31): nothing in either implementation is strongly polynomial in practice; the paper's reductions run
  around a labelled exact side solver, 10^3–10^4× slower than simplex.
- All results need explicitly given input; for explicit-state model checking every bound is exponential in the model.
- Two-player stochastic games are not strongly polynomial in the paper (only deterministic or one-player).
- Lean proves rational LP feasibility + optimization only (axioms propext, Quot.sound, Classical.choice; static audit clean;
  partial build 319/1552 modules, 0 errors). QP, LCP, contractions, games, tropical, the real-number model and strict
  complementarity are not formalized. Paper slip: Lemma 5.1 should read 2 − 2Dη.
- Smelt applicability: tropical feasibility — no measurable benefit (only 2 `numeric_max` sites; difference constraints
  suffice); games — mathematically inapplicable; ranking functions — deferred (no consumer in codegen).

Private downstream (non-Smelt) work is tracked outside this repository.
