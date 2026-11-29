# Proof scope: what the Lean formalization proves

Pin: openai/math `3344da59991ed94f9ba711217b29c1d760badfa6` (Nov 24 2026; `git fetch` on 2026-11-28 shows no later
commit touching `lean/OAI/Optimization`, `lean/ComparatorChallenges/LinearProgramming.lean`, `lean/docs/380.md` or
the manuscript). Paths below are relative to `~/scratch/splp/oai-math/lean/`.

## 1. The two verified theorems (exact statements)

Comparator configuration `ComparatorChallenges/LinearProgramming.json`: challenge module
`ComparatorChallenges.LinearProgramming`, solution module `OAI.Optimization.LinearProgramming.Optimization`,
theorems `strongly_polynomial_feasibility`, `strongly_polynomial_optimization`, **permitted axioms
`propext`, `Quot.sound`, `Classical.choice`** (the three standard Lean/Mathlib axioms), `enable_nanoda: false`.
The challenge file states them with `by sorry`; the comparator checks that the solution module proves the same
statements using only the permitted axioms. Registered in `formalization.yaml:1491-1497`.

`ComparatorChallenges/LinearProgramming.lean:146-170` (identical text in
`OAI/Optimization/LinearProgramming/Specification.lean:54-72`):

```lean
def StronglyPolynomialFeasibility : Prop :=
  ∃ (p : Program) (c e bC bE : Nat), ∀ (m d : Nat), 0 < m → 0 < d →
    ∀ (A : Matrix (Fin m) (Fin d) ℚ) (b : Fin m → ℚ),
    ∃ (k : Nat) (t : Fin (k + 1) → State ℚ),
      Trace p (start [m, d] (lpInput A b)) k t ∧ k ≤ polyBound c e (m + d) ∧
      (∀ i, scalarBound (polyBound bC bE (totalBits (lpInput A b))) (t i)) ∧
      FeasibilityOutput A b (t (Fin.last k))

def StronglyPolynomialOptimization : Prop :=
  ∃ (p : Program) (c e bC bE : Nat), ∀ (m d : Nat), 0 < m → 0 < d →
    ∀ (A : Matrix (Fin m) (Fin d) ℚ) (b : Fin m → ℚ) (obj : Fin d → ℚ),
    let input := lpInput A b ++ List.ofFn obj
    ∃ (k : Nat) (t : Fin (k + 1) → State ℚ),
      Trace p (start [m, d] input) k t ∧ k ≤ polyBound c e (m + d) ∧
      (∀ i, scalarBound (polyBound bC bE (totalBits input)) (t i)) ∧
      OptimizationOutput A b obj (t (Fin.last k))

theorem strongly_polynomial_feasibility : StronglyPolynomialFeasibility := by sorry   -- :167
theorem strongly_polynomial_optimization : StronglyPolynomialOptimization := by sorry -- :170
```

Output predicates (`LinearProgramming.lean:119-144`):

- `Feasible A b x := A *ᵥ x ≤ b`
- `Certificate A b y := 0 ≤ y ∧ Aᵀ *ᵥ y = 0 ∧ b ⬝ᵥ y < 0 ∧ #{i | y i ≠ 0} ≤ A.rank + 1`
- `FeasibilityOutput`: tag 0 and `Feasible A b x` (x in registers 0..d−1), or tag 1 and `Certificate`.
- `OptimizationOutput`: tag 0 `Certificate`; tag 1 `Feasible A b x ∧ 0 ≤ y ∧ Aᵀy = c ∧ cᵀx = value ∧
  bᵀy = value ∧ ∀ z, Feasible A b z → cᵀz ≤ value`; tag 2 `Feasible A b x ∧ A v ≤ 0 ∧ cᵀv = 1`.

Proofs:

- `OAI/Optimization/LinearProgramming/Feasibility.lean:13-15`:
  `obtain ⟨subspace⟩ := NormalSubspace.normal_decision; exact Recovery.Principal.feasibility_of_subspace subspace`
- `OAI/Optimization/LinearProgramming/Optimization.lean:13-14`:
  `PrimalDual.stronglyPolynomialOptimization_of_feasibility strongly_polynomial_feasibility`
- `NormalSubspace/Unconditional.lean:10-11`:
  `normal_decision := normal_decision_of_primitives PriceGame.extremalSignRecovery Compression.onlineMinorCompression`

### The side-decision interface (useful seam for implementations)

`NormalSubspace/Spec.lean:18-28`, `structure Spec`: one RAM program, polynomials `clock`, `height`, and

```lean
run : ∀ (r s : ℕ) (hn : 0 < r+s) (D : Matrix (Fin r) (Fin (r+s)) ℚ) (E : Matrix (Fin s) (Fin (r+s)) ℚ),
  LinearIndependent ℚ D.row → LinearIndependent ℚ E.row → D*Eᵀ=0 →
  ∃ k ≤ clock.eval (r+s), ∃ tr, Trace program (start [r,s] (entries D ++ entries E)) k tr ∧
    (∃ answer : Bool, output = answer.toNat ∧
      (answer=true ↔ ∃x∈span ℚ (rows of D), 0 ≤ x ∧ 0 < x 0)) ∧
    ∀ i j, ratBits ((tr i).data j) ≤ height.eval (inputSize D E)
```

i.e. given row bases of `C` and `C^⊥`, decide the side of coordinate 0. This is the manuscript's "side decision"
(§2.1, §3.2). `Recovery.Principal.feasibility_of_subspace` (`Recovery/PrincipalProgram.lean:41-47`) turns any such
`Spec` into `StronglyPolynomialFeasibility` (circuit recovery + output normalization). Implementations should
expose the same interface so that the side oracle can be swapped (ALGORITHM_SPECIFICATIONS.md §A).

### The two primitives as formalized (they differ from the manuscript's statements)

- `OracleSpec/PriceGame.lean:43-47` `ExtremalSignRecovery` (docstring: "Theorem 1.3 of *A strongly polynomial
  algorithm for linear programming*"): one bit program, time `coefficient·(N + log2(R+1) + 1)^degree`, queries
  `(i, prices)` answered by one bit; hypotheses are a **single hidden sign** `positive`, an active set containing a
  given `anchor`, and natural costs ≤ R; only a minimizer of `costs i ± prices i` on the active set must answer the
  hidden sign; the output is **the hidden sign** (one bit). This is a one-sided variant of manuscript Theorem 2
  (which handles mixed-sign slot sets and outputs a price vector meeting every consistent hypothesis); it suffices
  for LP because every witness circuit lies in C or in C^⊥. Proved in `PriceGame/ExtremalSign.lean:13`.
- `OracleSpec/Compression.lean:122-135` `OnlineMinorLogCompression`: init/serve RAM programs; for row bases D, E,
  every adaptive request stream has replies with **restarts ≤ `Cᵣ · n² · (log2(2n)+1)`** and every prefix
  `extension`-consistent. Note the formal restart bound `O(n² log n)` is sharper than the manuscript's
  `D − 1 = (d+1)^6 − 1` (Lemma 5.1). Proved in `Compression/ServiceTheorem.lean:18`.

The docstrings cite theorem numbers "1.1", "Corollary 1.2", "1.3", "8.1" of a differently titled draft
("A strongly polynomial algorithm for linear programming"); the released manuscript numbers them Theorem 1,
(the optimization part of) Theorem 1, Theorem 2, and the ordered-field remark of §3.4.

## 2. Axiom / trust audit (static, whole import closure)

Import closure of `OAI.Optimization.LinearProgramming.Optimization`: **1552 local modules, 163,418 lines** (1515 under
`OAI/Optimization/LinearProgramming/`, 37 under `OAI/Computability/QuantumFactoring/` (bit-stack RAM
infrastructure)), external roots `Mathlib`, `Batteries`, `HexLLL`, `HexLLLMathlib`, `HexGramSchmidtMathlib`,
`HexMatrix`, `HexMatrixMathlib` (leanprover/hex-* v0.5.0 packages; `HexBareiss` gets a compatibility patch
`patches/HexBareiss-lean4341.patch`, 180 lines).

Grep of every closure module with comments stripped, for `sorry admit native_decide implemented_by axiom
opaque unsafe extern ofReduceBool`:

| Pattern | Hits |
|---|---|
| `sorry`, `admit` | 0 |
| `axiom` declarations | 0 (the 6 textual hits in `OAI/` are inside doc comments, none in the closure) |
| `native_decide`, `decide +kernel`, `ofReduceBool`, `implemented_by`, `@[extern]`, `unsafe` | 0 |
| `opaque` | 1: `PriceGame/FixedShareCombinedWire.lean:112` `private opaque taggedTrialBound : Bound … := <term>` — an opaque constant *with a value*; adds no axiom (Lean checks the value), only hides the polynomial from unfolding |
| `#print axioms` | 0 in the tree (I added one, see §4) |

External packages (Mathlib, Hex*) were not grep-audited line by line; the comparator's permitted-axiom list
would reject any other axiom reached through them.

## 3. The RAM model's assumptions (what "strongly polynomial" means formally)

`ComparatorChallenges/LinearProgramming.lean:12-97`:

1. Data registers hold ℚ; instructions `const (q : ℚ)` (rationals embedded in the fixed program), `copy`, `add`,
   `sub`, `mul`, `div` (undefined on a zero divisor: the trace cannot continue), indirect `load/store` through
   address registers, `branchLT` on data.
2. Address registers hold ℕ; `addrConst`, `addrCopy`, `incr`, `decr`, `addrLoad`, `addrStore`, `branchAddrLT`.
   No ℚ→ℕ conversion and no address arithmetic beyond ±1, so address values are bounded by constants + dims + steps:
   no hidden bit-unpacking of scalars.
3. Unit cost per instruction; step bound `k ≤ c·(m+d+1)^e` depends **only on the dimensions**.
4. Bit bound: every data register of every state has `ratBits ≤ bC·(totalBits input + 1)^bE`, where
   `ratBits q = 3 + log2|num q| + log2 (den q)` on the **reduced** fraction. The integer-pair (unreduced) convention
   of §3.4 is not formalized.
5. One program for all (m, d); input is A row-major then b (then c); dims in address registers 0, 1.
6. Constants `c e bC bE` are existential. They are not extracted; intermediate envelopes in the development use
   exponents such as 274, 300, 602, 605, 1510 on intermediate size parameters (grep), consistent with a galactic
   degree.

## 4. Lean build (attempted)

Lean/elan were not installed. Toolchain `leanprover/lean4:v4.34.1` (`lean-toolchain`); the full `lakefile.lean`
requires ~40 unrelated packages (carleson, sphere-eversion, PNT, …). I built a **slim audit workspace**
(`~/scratch/splp/leanbuild/`): symlinks to the same `OAI/` and `ComparatorChallenges/` sources, a lakefile with only
`mathlib @ d13f23b7`, `HexLLLMathlib @ 76110838`, `HexBareiss @ fea7d537` (+ the repo's patch), and the original
manifest filtered to those packages and their transitive deps (same revisions). elan in `~/scratch/splp/elan`.
`lake exe cache get` fetched 8908 Mathlib oleans in ~2.5 min (7.7 GB `.lake` + 3.0 GB toolchain). Then
`taskset -c 0-3 nice -n 10 lake build OAI.Optimization.LinearProgramming.Feasibility
OAI.Optimization.LinearProgramming.Optimization ComparatorChallenges.LinearProgramming` (Lake 5.0 has no `-j`; 4
cores pinned with taskset), 60-minute timeout, then `lake env lean Axioms.lean` with
`#print axioms` for both theorems.

**Outcome: not completed; stopped as exceeding the budget.** Dependency resolution and the Mathlib cache worked
(the slim workspace resolves; the HexBareiss patch applies cleanly). In 17 minutes of wall time on 4 pinned cores
Lake compiled **319 of the 1552 closure modules with 0 errors and 0 `sorry` warnings** (per-module wall times
mean 47 s, max 285 s; throughput fell from ~20 to ~5 modules/min as the heavier `Recovery/`, `Elimination/`,
`RAM/` modules started). The remaining 1233 modules extrapolate to roughly 2–4 more hours on 4 cores, so I
stopped the build at 21:19 UTC. **No `#print axioms` output was obtained**; the axiom statement in §2 rests on
the static audit plus the comparator configuration. Caches deleted afterwards (they were
`~/scratch/splp/leanbuild/.lake`, 8.3 GB, and `~/scratch/splp/elan`, 3.0 GB); the scripts `build.sh`,
`build2.sh`, `Axioms.lean`, the slim `lakefile.lean`/`lake-manifest.json` and the logs `build.log`,
`build-full.log` remain in `~/scratch/splp/leanbuild/` (80 KB). To finish: rerun `build.sh` (re-downloads
~11 GB in ~3 min), then `build2.sh` without the 3600 s timeout on a machine where 4+ cores for several hours are
acceptable, or run the official comparator.

## 5. What is NOT formalized

| Manuscript claim | Status |
|---|---|
| Theorem 1 over **real numbers** / ordered fields (BSS model, Tarski transfer §3.4) | not proved; `StronglyPolynomialOrderedFieldFeasibility` is *defined* (`Specification.lean:76-81`, normalized certificate `bᵀy = −1`) but no theorem proves it |
| Theorem 1 item 1 **strict complementarity** `s + y > 0` | not in `OptimizationOutput` (only optimality + equal values) |
| Integer-pair (unreduced) arithmetic convention | not formalized (reduced `ratBits` only) |
| `m = 0` or `n = 0` | excluded (`0 < m`, `0 < d`) |
| Theorem 2 in full generality (mixed-sign hypotheses, price-vector output) | only the one-sided sign-recovery variant `ExtremalSignRecovery` |
| Theorem 3 (calibration), Theorem 4 (compression) as stated | used internally in RAM form (`Geometry/`, `Compression/`, `Lattice/` incl. an LLL development); compression restart bound formalized as `O(n² log n)`; no standalone comparator statements |
| Theorem 5 (monotone LCP), Corollary 6 (convex QP, AVI), Corollary 7 (Lorentz) | not formalized |
| Theorem 8 (contractions), Corollary 9, Proposition 10 | not formalized (oracle-machine infrastructure in `Contract/`, `Contraction/` only) |
| Theorem 11 (games: discounted, mean payoff, priority/parity, SSG, MDP with real probabilities) | not formalized (`Games/` holds continued-fraction value recovery and encoding lemmas, no game theorem) |
| Corollary 12 (tropical feasibility) | not formalized |
| Bit-length claims for QP/games/tropical | not formalized |
| The companion Hirsch paper | separate comparator statements in `ComparatorChallenges/Hirsch.lean` (not audited here) |

The community-revised page (mathcommunity.github.io/oai-math-revised, updated 2026-11-27) states "Nobody has checked
whether the Lean statements say what the paper claims"; §1 above is that check for the LP statements: they match
Theorem 1 for rational data except for strict complementarity, the ray normalization, and `m, n ≥ 1`.
