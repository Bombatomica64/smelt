# Shared conventions (Rust smelt-optimization <-> Go port in a private downstream verifier)

Owner: lead orchestrator. Agent A may refine with a changelog entry at the bottom; B and C follow it.
Upstream pins: openai/math 3344da59991ed94f9ba711217b29c1d760badfa6 (paper LaTeX at
~/scratch/splp/oai-math/preprints/Strongly-polynomial-linear-programming-November-24-2026/build/main.tex),
(the Go port pin is recorded privately).

## Numbers
Every number in fixtures is an exact rational string: "-3", "7/2", "0". Denominator > 0, reduced. No floats anywhere
in fixtures or certificates.

## LP canonical form (fixture input)
  maximize   c^T x
  subject to A x <= b      (m rows, n columns)
             x free (no implicit sign constraint; nonnegativity is written as rows -x_j <= 0)
JSON: {"kind":"lp","name":..., "n":n, "m":m, "A":[[...]...], "b":[...], "c":[...], "expect": {...}}
A feasibility problem is an LP with c = 0.

## LP outcome + certificates (both implementations emit exactly this)
- {"status":"optimal", "x":[...], "y":[...], "value":"..."}
    check: A x <= b; y >= 0; A^T y = c; b^T y = c^T x = value.
- {"status":"infeasible", "y":[...]}          (Farkas)
    check: y >= 0; A^T y = 0; b^T y < 0.
- {"status":"unbounded", "x":[...], "d":[...]}  (feasible point + improving ray)
    check: A x <= b; A d <= 0; c^T d > 0.
Certificate checkers must be standalone (< ~100 lines, only exact rational arithmetic, no solver code shared).

## Games (fixture input)
Arena: {"kind":"game", "vertices":[{"id":0,"owner":"max"|"min"|"random","priority":k?,"weight"?:...}],
        "edges":[{"from":u,"to":v,"weight":"w","prob":"p"?}]}
Every vertex has >= 1 outgoing edge. Random vertices: probs > 0 summing to exactly 1.
Objectives: "meanpayoff" (max maximizes liminf average edge weight, value per vertex),
"discounted" with "lambda" in (0,1) rational, "parity" (max priority seen infinitely often even => Max wins),
"reachability"/"safety" with "target":[ids], "stochastic_reach" (value = Max's optimal probability).
Outcome: {"values":{vertex:"rational"}, "strategy_max":{v:succ}, "strategy_min":{v:succ}} plus a certificate
that a simpler checker validates (positional strategies fixed => one-player / Markov-chain check).

## Tropical feasibility
Constraint i: max_j (A_ij + x_j) <= max_j (B_ij + x_j), entries rational or "-inf".
Outcome: {"status":"feasible","x":[...]} (check by evaluation) or {"status":"infeasible", certificate per A's spec}.

## Unsupported / errors
Inputs outside the model (non-rational, malformed, empty arena edge set) => error kind "unsupported" with reason.
Never silently coerce.

## Fixture location
~/scratch/splp/spec/vectors/*.json (owned by Agent A; B and C read, and may add their own under vectors/b-* and
vectors/c-* respectively). Final copies get vendored into each repo's testdata.

## Changelog

- 2026-11-28 (Agent A). Refinements, all backward compatible with the text above; vectors in `vectors/` follow them
  and `tools/check_certificates.py` implements the checks.
  1. **LP optimal**: `expect` also carries `"strictly_complementary": true` (Theorem 1 item 1: s = b − Ax, s + y > 0
     componentwise; checkers verify it when the flag is present), `"unique_x"`, `"unique_y"` (compare x/y exactly only
     when true), `"rank_A"`, `"tight_at_every_optimum"` (row indices with zero slack at every optimum).
     Implementations should emit strictly complementary pairs (the paper's output) but a merely optimal pair is a
     valid certificate.
  2. **LP infeasible**: `|supp y| ≤ rank A + 1` is part of the certificate (Theorem 1 item 3, Lean `Certificate`);
     expected y is normalized to `bᵀy = −1`; `expect.support` gives its support size.
  3. **LP unbounded**: expected ray normalized to `cᵀd = 1` (Lean `OptimizationOutput` tag 2); checkers accept any
     `cᵀd > 0`.
  4. **Games**: no parallel edges in fixtures (strategies name successor vertices). Payoffs: `meanpayoff` = liminf
     average edge weight (paper: same values and policies for limsup); `discounted` uses the paper's unnormalized
     `Σ_{k≥0} λ^k w(e_{k+1})` (value satisfies `v_i = ext (w + λ v_j)`); `parity` keeps **max**-parity on vertex
     priorities (the paper uses min-parity on outcomes; map `p ↦ 2⌈Pmax/2⌉ + 2 − p`); `reachability` and
     `stochastic_reach` = probability of eventually visiting `target` (target made absorbing); `safety` =
     probability of never leaving `target` (the safe set). Random-vertex edges may carry weights.
     Game `expect.certificate` kinds: `bellman` (discounted: values satisfy the Bellman equation, strategies attain
     it), `gain_bias` (mean payoff and reachability-type objectives, after the mean-payoff encoding: `h_lower` with
     `v_i ≤ P_a v`, `v_i + h_i ≤ r_a + P_a h` for all actions of the Min-MDP with `strategy_max` fixed; `h_upper` with
     the reversed inequalities for the Max-MDP with `strategy_min` fixed), `parity_regions` (deterministic arenas:
     with `strategy_max` fixed every cycle reachable from a value-1 vertex has even max priority; with
     `strategy_min` fixed every cycle reachable from a value-0 vertex has odd max priority).
     `expect.optimal_positional_strategies` counts optimal positional strategies (> 1 means compare values only).
  5. **Tropical**: input `{"kind":"tropical","m","n","A","B"}` (rows r: `max_j (A_rj + x_j) ≤ max_j (B_rj + x_j)`).
     Outcome `{"status","x","certificates"}`: `x` is a maximum-support solution (finite exactly where some solution is
     finite, Corollary 12), `-inf` elsewhere; `status = "feasible"` iff x is finite everywhere, else `"infeasible"`
     (no solution in R^n; note the all-(−inf) vector always solves the system). For every `-inf` coordinate i,
     `certificates[i]` maps coordinates to rows (a Min positional strategy in the AGG game) such that, following
     row `certificates[i][k]` from coordinate k and any finite `B` entry from a row, every cycle reachable from i has
     negative total weight `Σ(−A_{rk}) + Σ B_{rj}` (rows with an empty right side are allowed dead ends).
