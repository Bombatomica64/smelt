# Strongly polynomial LP mission — Smelt-side status (paused)

Paused on Sun 29 Nov 2026 13:00 Europe/Rome; resumes no earlier than Fri 4 Dec 2026 17:00.
Nothing below is merged into `main` except PR #600. Every branch is pushed to origin.

Upstream pin: openai/math `3344da59991ed94f9ba711217b29c1d760badfa6` (paper LaTeX + Lean). No corrections upstream
or on the community-revised page as of the pause.

## Landed
| What | Where |
|---|---|
| JS `xs[k]` with fractional / NaN / ±Inf / >2^53 key read a real element (truncating `as i64`); `?.[]` and `any` reads counted `-1` from the end | PR #600, squash `6b41ddecf` on `main` (example `206_fractional_index_is_a_property_key`, node-matched) |

## Pushed, not merged (need review)
| Branch | Head | Content | State |
|---|---|---|---|
| `splp/optimization-crate` | `101282cbe` | `crates/smelt-optimization`: exact rational LP (`PaperBackend` = Theorem 1 reductions with a labelled reference side solver; `ReferenceSimplex`), certificates + standalone checker, games, tropical (Cor 12), Thm 8 fixed point, bench | clippy ratchet + source rules green; 87 shared vectors pass |
| `splp/optimization-audit` | `dfbf041ab` | independent audit tests (`tests/audit.rs`, `testdata/audit/FINDINGS.md`): 223 LPs vs Python reference agree; game checker not a trust gate | verdict sound-with-caveats |
| `splp/optimization-fixes` | `b2673bfcb` | crate + audit + fixes F1–F7 (game checker dispatches on the instance objective, λ∈(0,1), arena validation, rejection tests; Zwick–Paterson discount bound for deterministic mean payoff) | crate tests green; bound λ ≥ 1−1/(4n³W) written from memory, verify against ZP96 (results stay LP-certified either way) |
| `splp/certified-bounds` | `6b5088fd6` | opt-in `--certified-bounds`: MIR pass `opt/index_bounds`, LP-certified `0 <= i < len` facts re-checked by `check_implication` before use; `Place::Index { bounds }`; checked `xs[i]` emission; `docs/certified-bounds.md` | see below |
| `t3/strongly-polynomial-lp-integration` (this worktree) | — | this file + `docs/research/strongly-polynomial-lp/` (math audit, proof scope, algorithm specs, conventions, 87 test vectors, Python reference solver/checker, analysis design) | docs only |

### `splp/certified-bounds` evidence and open items
- Flag off: 181/181 goldens byte-identical. Flag on: 73/77 integer-index list reads proven in bounds (4 unproven = 3
  negative controls + a correctly refused field re-read); all 44 changed programs print their expected stdout.
- 355 LPs (largest 21×5), 0 certificates rejected; `mir.index_bounds` 0.67 s over the corpus vs 6.6–8.4 s `mir.optimize`.
- Runtime: no measurable gain on an index-heavy micro-benchmark (283 vs 285 ms median). The value is precise code, not speed.
- Planted defects caught: call-invalidation removed, closure calls as harmless, checker skipping `y >= 0`, corrupted certificates.
- Before merge: rebase on `splp/optimization-fixes` (or main once the crate lands); renumber example `204_certified_in_bounds`
  (main already has 204–206); fix the two deslop `field-leak` findings (`Oracle::stats`, `Oracle::corrupt`); run the full
  `cargo test`; regenerate typedness / SmeltUnknown reports if the PR regenerates a corpus.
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
