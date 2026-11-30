# smelt-optimization

Exact rational linear programming, certificates, games and tropical feasibility,
following OpenAI's *Strongly polynomial linear programming* (November 24, 2026;
openai/math `3344da59991ed94f9ba711217b29c1d760badfa6`). Library only; nothing in the
transpiler uses it yet. Its intended consumer is LP-backed static analysis on MIR
(Farkas-based invariant validation, ranking-function synthesis).

**Read this first.** The paper's strongly polynomial algorithm is not something this
crate runs. Its price search needs at least `2^76` probes for any `N >= 1`, its
calibration works at `10^4 N^2` bits of precision, and its compression step stores
numbers of about `10^19` bits at `N = 31` (Agent A's `ALGORITHM_SPECIFICATIONS.md`,
section F, derives these from the paper's constants). What this crate does is
implement the paper's *reductions* faithfully, put a clearly labelled exact
reference solver at the seam where the galactic part would go, and run the parts
whose proofs it can follow faithfully on tiny instances. Nothing here is strongly
polynomial, and the Lean formalization of the paper verifies the mathematics, not
this Rust code.

## Public API for analysis clients

```rust
use smelt_optimization::lp::{LpBackend, LpProblem, LpOutcome, ReferenceSimplex};
use smelt_optimization::paper::PaperBackend;

// maximize c^T x  subject to  A x <= b, x free
let problem = LpProblem::from_rows(rows /* Vec<Vec<Rat>> */, b, c)?;
let outcome: LpOutcome = PaperBackend::direct().solve(&problem)?;   // or ReferenceSimplex::new()
match outcome {
    LpOutcome::Optimal { x, y, value } => { /* A x <= b, y >= 0, A^T y = c, b^T y = c^T x = value */ }
    LpOutcome::Infeasible { y }        => { /* Farkas: y >= 0, A^T y = 0, b^T y < 0, |supp y| <= rank A + 1 */ }
    LpOutcome::Unbounded { x, d }      => { /* A x <= b, A d <= 0, c^T d > 0 */ }
}
```

`LpBackend::solve(&self, &LpProblem) -> Result<LpOutcome, LpError>`; `LpError` is
`Unsupported(reason)`, `Malformed(reason)` or `Internal(reason)` (a bug). Every
outcome can be re-checked with `certificates::lp`. For Farkas-style invariant
validation use `PaperBackend::feasibility(&a, &b) -> Result<Feasibility, LpError>`
(`Feasible(x)` or `Infeasible(y)` with minimal support). `PaperBackend::direct()`
returns strictly complementary optimal pairs (`b - A x + y > 0`), which is what a
ranking-function synthesizer wants when it reads off the tight constraints.

## Theorem by theorem

| Paper | Module | Status |
| --- | --- | --- |
| Thm 1 (LP certificates) | `paper` | **Faithful pipeline**: homogenized slack space `C`, `C^⊥`; side decision at the homogenizing coordinate; circuit recovery by coordinate restriction, every trial recomputed from the original basis and the zero list; mixed strict/weak systems by `α >= 1` homogenization; unboundedness by `A r <= 0, c^T r > 0`; optimality by the single strict-complementarity system. Infeasibility certificates are circuits (`|supp y| <= rank A + 1`). |
| §4 side decision | `paper::sides` | Two oracles at the seam. `DirectLpSides` (**reference**): one exact LP per side question. `ExtremalPriceSides` (**paper route, tiny only**): Theorem 2's market driven by the §4 label test, see below. |
| Thm 2 (extremal prices) | `prices` | **Faithful to §5.1's proof** (one expert per hypothesis, market minimizer, least-payoff gains, `T > 2 log_{1+η} M` rounds, coordinatewise median). The market minimizer is computed exactly by Kelley cutting planes with the separation oracle of §5.6 (the paper runs the ellipsoid method on that oracle). The pool is explicit and exponential; callers pass a restricted pool containing the hypotheses they need (the proof only uses the hypothesis under analysis). **Not implemented**: the recursive amplification of §§5.2–5.6 (`r = 2^19 + 1` probes per node, depth `D` with `(5/4)^D > 2N`, so `>= 2^76` probes). |
| Thm 3 (Calibration), §§6–7 (compression, Frank–Tardos, LLL) | — | **Not implemented.** On rational data the label test instead scales exactly by `2^{±⌊p_i⌋}`; each max-surplus slot of a circuit then carries more than `1/8` of the largest scaled entry, so the threshold is `1/16` and the paper's `ε`, `H`, `P` are unnecessary (the scaled space is exact, `Q ≡ 0`). This keeps correctness and loses the strongly polynomial bound: data bit lengths grow with the prices. |
| §4 label test | `paper::sides` | Faithful up to that substitution: label `+` iff some vector of the scaled space in `[0, 1]^N` has its `(i, +)` entry `>= 1/16`; Lemma 4.1's midpoint argument makes opposite slots exclusive. Each test is an exact LP (reference simplex), as the paper's "ordinary bit-polynomial LP". Demand bound `R` from the Hadamard bound of integer bases. Pool: one-sided hypotheses containing the target coordinate, `2R(R+1)^{N-1}` experts. |
| Thm 8 (max-norm contraction) | `fixed_point` | **Faithful reduction to Theorem 2** (`δ = γε/16`, label = sign of `f(x') - x` with `x'` clipped and rounded to the `δ`-grid, oracle read to `b + k + 4` bits, output clipped and rounded). Runs on the flat market, so the pool is `(2^{b+k+6} + 1)^n`: tiny `n, b, k` only. Reference: rounded value iteration with an explicit error bound. Nonexpansive variant and Cor. 9 / Prop. 10 not implemented. |
| Thm 11 (games) | `games` | Discounted: Hoffman–Karp strategy iteration (**reference**) with a `bellman` certificate. Mean payoff: **paper-inspired route** — discount towards one (`λ = 1 - 2^{-k}`, Blackwell optimality, §9.1) with strategy iteration, then LP policy evaluation (§9.2 one-player LPs, any `LpBackend`) of both strategies; equal guarantees certify the pair (`gain_bias`). The §9.3 clipped halving loop needs Prop. 10 and is not implemented, and the `Q(t)` symbolic LP is replaced by the dyadic discount sequence. Parity (deterministic, max-parity): Jurdziński's `(-n)^rank` weights to mean payoff, `parity_regions` certificate; stochastic parity returns `Unsupported`. Reachability / safety / stochastic reach: absorbing-target encoding (§9), `gain_bias`. References: positional enumeration (`brute_force`), Zielonka, attractors. Two-player *stochastic* games are not strongly polynomial in the paper either (bit-polynomial in the probabilities). |
| Cor 12 (tropical) | `tropical` | **Faithful**: Akian–Gaubert–Guterman game, values by the mean-payoff solver, least walks with Max's strategy fixed (Bellman–Ford); certificates for `-inf` coordinates are Min strategies with only negative reachable cycles. Reference: brute force over supports and attaining terms. |
| §8 arithmetic | `arith`, `linalg` | Exact `BigRational`; fraction-free Bareiss elimination (every intermediate is a minor). The paper's Newton-identity determinant and pair representation are not used. Every `+ − × ÷` (and each Bareiss integer step) is counted with the max bit length; comparisons are not counted. |

## Certificates

`certificates` is a standalone checker sharing no code with any solver except the
rational type and the plain JSON structs. The LP checks follow `CONVENTIONS.md`
(including `|supp y| <= rank A + 1` and strict complementarity when claimed). The
game and tropical checks port Agent A's `tools/check_certificates.py` (certificate
kinds `bellman`, `gain_bias`, `parity_regions`; tropical negative-cycle
certificates). Every solver output in the tests goes through them.

## Tests

* `tests/vectors.rs`: all 87 shared vectors vendored in `testdata/vectors`
  (55 LP, 22 game, 10 tropical) — solved, checked, and compared with `expect`
  (status, optimal value, game values, tropical support). LP vectors run on both
  `ReferenceSimplex` and `PaperBackend::direct()`. The vectors' own `expect`
  certificates also pass the ported checker.
* `tests/differential.rs`: deterministic generators (xorshift; `proptest` is not in
  the lockfile): paper pipeline vs reference simplex on random LPs (status, value,
  certificates, strict complementarity, Farkas support), extremal-price side
  decisions vs reference feasibility, strategy iteration vs enumeration
  (discounted), the mean-payoff route vs enumeration on both LP backends, parity
  reduction vs Zielonka, reachability reduction vs attractors, tropical game route
  vs brute force, Theorem 8 vs exact fixed points.
* Unit tests in `arith`, `linalg`, `prices`.

## Measured results

Release build, one thread, this machine (`examples/bench.rs --max-m 12 --max-bits 256`;
`m` counts all rows, including the `2n` box rows; `ops` are counted rational and
fraction-free integer operations; `bits` the largest reduced-fraction bit length):

| family | m x n, input bits | reference simplex ops / bits / ms | paper pipeline (reference sides) ops / bits / ms |
| --- | --- | --- | --- |
| dimension | 6 x 2, 3 | 107 / 5 / 0.04 | 121 054 / 27 / 30 |
| dimension | 14 x 4, 3 | 1 523 / 20 / 0.6 | 1 622 523 / 76 / 583 |
| dimension | 26 x 7, 3 | 11 110 / 71 / 5 | 41 222 563 / 253 / 24 038 |
| bits | 10 x 3, 8 | 689 / 57 / 0.4 | 608 338 / 201 / 398 |
| bits | 10 x 3, 64 | 446 / 193 / 0.5 | 469 011 / 1 588 / 1 608 |
| bits | 10 x 3, 256 | 617 / 1 271 / 3 | 745 403 / 6 124 / 9 828 |

* With dimension fixed, the paper pipeline's operation count is flat in the input
  bit length (about 0.5M ops from 1 to 256 bits): the pipeline's *step* count
  depends on the dimensions only, as in the paper; the dependence on bits is in
  the side oracle (a simplex here). Its largest intermediate is about 24 times the
  input bit length, i.e. linear in the input bits at fixed dimension.
* Recomputing every restriction from the input (instead of re-eliminating an
  already eliminated basis) cut the largest intermediate from 16 508 to 253 bits at
  `26 x 7` and from 144 178 to 6 124 bits at 256-bit data.
* The paper pipeline costs 10^3–10^4 times the simplex: it makes `O(N)` side
  decisions per feasibility call, and the optimality system has `N = 3m + 2n + 3`.
* Extremal-price side decisions (Theorem 2's flat market + label tests) decide
  feasibility of systems with `m <= 2` in 0.03–1 s and 1.6M ops; larger systems
  exceed the expert-pool limit and return `Unsupported`.
* Theorem 8 on a 1-d contraction (`b = 1`): `k = 2, 4, 6` bits of accuracy took 33,
  39, 47 oracle evaluations and 1.4M, 7.0M, 34.6M ops (pool `2^{k+7} + 1`
  experts); value iteration needs 4, 6, 8 evaluations and < 60 ops. The price
  search's query count grows linearly in `k`, as the theorem says; its cost per
  query is the exponential pool.

Test run (debug, `cargo test -p smelt-optimization`): 14 unit tests, 11
differential tests (+1 ignored 2-d Theorem 8 case with 16 641 experts: passes in 239 s in release), 5 vector
suites; all 87 vectors pass on every backend they run on.

## Known limitations and open problems

* No strongly polynomial code path exists; see the first section.
* `ExtremalPriceSides` refuses pools above its limit (`Unsupported` with the size).
  It decides feasibility only for `N = m + 1 <= 3` or so; the unboundedness and
  optimality systems (`N = m + 3`, `N = 3m + 2n + 3`) are out of reach, so for
  `c = 0` it returns `y = 0` and for `c != 0` the optimality system is refused.
* Mean payoff: the loop over `λ = 1 - 2^{-k}` stops at the first certified pair; the
  result is always certified by the LP evaluation; only termination depends on a
  Blackwell threshold. On deterministic arenas the loop is capped by the
  Zwick–Paterson bound (TCS 158, 1996, Theorem 5.2 and the remark after it:
  `|v(λ) - v| <= 2 n (1 - λ) W`, `λ = 1 - 1/(4 n^3 W)`; the step from that value bound to
  strategy optimality, with a factor-16 margin, is in `games::solve`) computed from `n`
  and the weights' bit lengths (so a 300-bit weight is solved). Arenas with random vertices keep the constant
  `MAX_DISCOUNT_EXPONENT = 256` and return `Unsupported` past it: no threshold is claimed.
* Discounted solving uses strategy iteration only; the LP route (`games::onep`) is
  used for mean-payoff certification and is available for discounted MDPs.
* Parity on stochastic arenas (priority mean payoff, §9.1) is not implemented.
* Theorem 8 inherits the flat market's exponential pool.
