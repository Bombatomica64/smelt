# Mathematical foundations: what "Strongly polynomial linear programming" establishes

Agent A (research and proof audit). Source: OpenAI, *Strongly polynomial linear programming*, November 24 2026,
openai/math @ `3344da59991ed94f9ba711217b29c1d760badfa6` (LaTeX in
`preprints/Strongly-polynomial-linear-programming-November-24-2026/build/*.tex`). Every claim below is tagged:

- **[Lean]**: proved in Lean at the pin (see PROOF_SCOPE.md for exact statements and the audit).
- **[MS]**: manuscript claim only (proof in the paper, not machine-checked, not reproduced by me).
- **[A]**: my own reproduction or calculation (scripts in `tools/`, or arithmetic shown inline).

Section/equation numbers are the paper's (`\numberwithin{equation}{section}`; theorems use one global counter, so
Theorem 1 LP, 2 prices, 3 calibration, 4 compression, 5 LCP, Cor. 6 QP, Cor. 7 Lorentz, Theorem 8 contraction,
Cor. 9 PA circuits, Prop. 10 offsets, Theorem 11 games, Cor. 12 tropical; lemmas are numbered per section).
Section numbers (one `\section` per file, in `main.tex` order): §1 introduction (1.1 consequences, 1.2 earlier
approaches), §2 overview "Finding exact certificates from partial signs" (`overview.tex`), §3 LP by pricing
(`lp.tex`), §4 calibration, §5 compression, §6 price search, §7 QP/LCP, §8 contractions, §9 games, §10 tropical
feasibility and further questions.

## 0. The model of computation (all results)

**[MS] Uniform real RAM (Blum–Shub–Smale)** (§1, after Theorem 1; §3.4 "Arithmetic and bit lengths"):
scalar operations `+ − × ÷(nonzero) compare copy` with constants 0, 1; control on indices and on explicit bit
strings is charged at bit cost; *the algorithm touches scalar inputs only through scalar operations*. A
strongly polynomial algorithm takes poly(m, n) such steps. Extensions claimed:

- every ordered field (Tarski transfer, §3.4 "Ordered fields"): the certificates are elements of the input field;
- rational input: every intermediate has bit length polynomial in the binary input length L, in two conventions:
  (i) reduced fractions, (ii) unreduced integer numerator/denominator pairs (fraction-free; the determinant is
  computed by Newton's identities on `M = D·B` with all denominators cleared, returning `(k!·c_k, k!·D^k)`).

**[Lean]** only the rational case, on a concrete RAM (`ComparatorChallenges/LinearProgramming.lean:12-97`): rational
data registers, `const q` with rationals fixed in the program, `add sub mul div(≠0)`, `branchLT` on scalars,
unit-cost natural-number address registers with `incr decr copy load store` (no arithmetic on addresses other
than ±1, so address values stay polynomially bounded), one fixed program for all dimensions. Bit length is the
*reduced* `ratBits q = 3 + log2|num| + log2 den` of every data register of every state.

**Explicit vs succinct: every result in the paper is for explicitly given input.** Step bounds are polynomial in
m, n (LP), in N (LCP), in the number of states/actions/outcomes (games), in m, n (tropical). Theorem 8
(contractions) is an oracle result but its dimension n and accuracy are *unary* parameters and each query is an
explicit point of `[-1,1]^n`. The paper itself lists LP over a separation oracle as open (§10 "Further questions":
"Theorem 1 takes the constraints as explicit input. For a polyhedron given by a separation oracle, known exact
algorithms also involve geometric parameters"). **Consequence for an explicit-state model checker**: a state graph that is exponential
in a succinct Go program gets running time exponential in the program size from every theorem here; nothing in
the paper gives a bound in the succinct description. The paper is relevant to an explicit-state model checker only after the arena has
been materialized explicitly (or abstracted to an explicit quotient).

## 1. Theorem 1 — strongly polynomial LP

| | |
|---|---|
| Statement | §1, `introduction.tex:21-35`; proof §3.3 `lp.tex:177-231` |
| Hypotheses | `A ∈ R^{m×n}`, `b ∈ R^m`, `c ∈ R^n` arbitrary reals, explicit; LP `max{cᵀx : Ax ≤ b}`, x free |
| Input model | real RAM (ordered field); rational input in either arithmetic convention |
| Output | exactly one of: (1) **strictly complementary** optimal pair: `s=b−Ax≥0, y≥0, Aᵀy=c, sᵀy=0, s+y>0`; (2) feasible x and ray r with `Ar≤0, cᵀr>0`; (3) Farkas `y≥0, Aᵀy=0, bᵀy<0` with `|supp y| ≤ 1+rank A` |
| Arithmetic complexity | poly(m, n) [MS]; degree not stated. Lower bound on the degree from the paper's own constants: the price search alone uses `O(N^60 log(NR+1))` probes (§6.6 "Running the markets"), with N ≈ m+1 for feasibility and N ≈ 3m+2n+3 for the strictly complementary system [A]. The Lean envelopes contain exponents 300, 602, 605, 1510 on intermediate size parameters [A, grep of the Lean tree]. |
| Bit complexity | rational input: all intermediates poly(L) bits [MS]; [Lean] for the rational RAM in the reduced convention |
| Formalization | [Lean] rational feasibility (exact Theorem 1 items 2-3 for feasibility: point or Farkas with support ≤ rank+1) and rational optimization with a **weaker** output: optimum = `(x, y, value)` with `Aᵀy = c`, `y ≥ 0`, `cᵀx = bᵀy = value` and `∀z feasible, cᵀz ≤ value` (strict complementarity **not** formalized); unbounded = feasible x and ray v with `Av ≤ 0`, `cᵀv = 1`; requires `m ≥ 1`, `n ≥ 1`. Real numbers / ordered fields **not** formalized (`StronglyPolynomialOrderedFieldFeasibility` is defined in `Specification.lean:76` and never proved). |

**How the proof is organized [MS].**

1. *Sides* (§2.1, §3 opening). For a subspace `C ⊆ R^N` each coordinate i has exactly one side: + if some
   nonnegative `v ∈ C` has `v_i > 0`, − if such a vector lies in `C^⊥` (Farkas + orthogonality). A witness of
   minimal support is a *circuit*.
2. *Homogenized slack space* (§3.3): `C = {(αb − Ax, α)}`, `C^⊥ = {(y, −bᵀy) : Aᵀy = 0}`, N = m+1. The side of
   the last coordinate decides feasibility; its circuit witness is a feasible point (+) or a Farkas certificate
   with support ≤ codim(C^⊥)+1 − 1 = 1 + rank A (−).
3. *Side decision by pricing* (§3.2): embed `W = C × C^⊥` on 2N slots `(i,±)`; a price vector p rescales slot
   `(i,h)` by `2^{−h p_i}` (reciprocal scaling, orthogonality preserved, `Q(y)=Σ y_{i+}y_{i−}` vanishes on every
   `WD`). Theorem 3 (calibration) returns a short rational approximate basis B of `WD` at each query; the
   label at i is `+` iff the LP feasibility test "∃ξ, ‖ξ‖∞ ≤ H, y = ξB, −ε ≤ y_s ≤ 2, y_{i+} ≥ 1/4" (eq. (3.2))
   succeeds, with `H = 2^{100N²}`, `ε = H^{−10}`, `2^{−P} = H^{−100}` (eq. (4.1)). Lemma 3.1 (midpoint) makes
   opposite labels exclusive. Every nonnegative circuit with calibrated demands is then a *consistent hypothesis*
   for Theorem 2, so `sgn(x_i)` of the returned prices is the side of i.
4. *Circuit recovery* (§3.2 "Recovering one circuit"): restrict coordinates j ≠ i to zero one at a time, keeping
   a restriction iff the side decision still says +; the final subspace is a line; solve for its generator. N
   side decisions, each from the original input plus the list of zeroed coordinates (bounded linear-algebra
   depth, §3.4).
5. *LP* (§3.3): (a) feasibility of `Ax ≤ b`; (b) `Ar ≤ 0, cᵀr > 0` (mixed strict/weak system, homogenized with
   α ≥ 1 and strict slacks ≥ 1); (c) otherwise the single mixed system
   `Ax ≤ b, y ≥ 0, Aᵀy = c, bᵀy = cᵀx, b − Ax + y > 0`, feasible by Goldman–Tucker, whose solution is the strictly
   complementary pair. Three feasibility calls.

**[A] Reproduction.** `tools/refsolve.py` independently computes all three Theorem 1 outputs (strictly
complementary pairs via the auxiliary programs of the proof of Theorem 1, Farkas supports reduced to
≤ rank+1) for 55 LPs; `tools/check_certificates.py` verifies them (see "Reproduction status" at the end).

## 2. Theorem 2 — extremal price search

| | |
|---|---|
| Statement | §2.1 `overview.tex:58-77`; proof §6 `prices.tex` |
| Setting | abstract online learning: slots `S = [N]×{±1}`; hypotheses = nonempty slot set with integer demands in `[−R,R]`; query price vectors `p ∈ Q^N`, receive labels `z ∈ {±1}^N` (adversarial) |
| Consistency | `s=(i,h)∈S, d_s(p) = max_{u∈S} d_u(p) ≥ 0 ⇒ z_i = h`, where `d_s(p) = a_s − h p_i` |
| Output | `x ∈ Q^N` with `h x_i ≥ a_s` for every slot of **every** hypothesis consistent with all answers |
| Complexity | bit time poly(N, log(R+1)) including query/answer bits; deterministic |
| Formalization | [Lean] as part of the LP proof (`PriceGame/*`, consumed by `NormalSubspace.normal_decision`); no standalone comparator statement |

Algorithm [MS] (§6): a recursive tree of *probes*. Leaves at depth D = least odd with `(5/4)^D > 2N`; each
internal node runs `r = 2^19+1` probes (root `r_0 = r + 3072⌈log(|E|+1)⌉`), constants `c = 2^{−14}`, `η = 1/16`,
light/heavy band `[γ,δ) = [3/16, 1/5)`. Each probe: (1) proposal y = minimizer of the market potential
`Φ(y) = Σ_e w_e U_e(y)` over an implicit pool E of experts (four guessed slots with demands, plus an optional
threshold pivot (level, slot, demand)); (2) recursive child call with history+y and wealth `c·w`; (3) query labels
at the child's prices x; feedback (6.2) `v_i = sgn(x_i − y_i)` or `z_i` on ties; (4) wealth update (6.6)
`w_e ← (1−c) w_e (1+η g_e) + w'_e`. Return coordinatewise medians. Experts are aggregated into polynomially many
*cells* (intervals of guesses and of guess differences); counts and sums over cells by discrete antiderivatives;
the market minimizer by the GLS ellipsoid method for well-described polyhedra, then lexicographic vertex.

**[A] Size of the tree with the paper's constants.** probes = `r_0 · r^{D−1}`. For N = 1: D = 5 → `r^4 ≈ 2^{76}`
probes. For N = 31 (LP with m = 30): `(5/4)^D > 62` → D = 19 → `r^{18} ≈ 2^{342}` probes. |E| ≈ `(2N)^5 (2R+1)^5 D`.
Polynomial, but not executable for any N ≥ 1. The constants are proof constants (Lemma 6.2 needs
`1 − 2(1−γ)^4 > 1/8`, Lemma 6.4 needs `−2η + σr/C ≥ ε` with `C = 3125`, `σ = 1/1024`); I re-derived these
inequalities and they hold (e.g. `σr/C = 524289/3200000 ≈ 0.164 > 2η + ε ≈ 0.129`), but shrinking r voids
the proof.

## 3. Sections 3–5 — label tests, calibration, compression, certificate recovery

**Theorem 3 (Calibration)** [MS] (`lp.tex:41-72`, proof `calibration.tex`). Input: ordered row basis `B_0` of
`W` on paired slots, precision `P ≥ 1`. Online: price query `p ↦` rational matrix B or *restart*. Guarantee:
since the last restart there is one demand assignment `a_s ∈ [1,R]`, `R = 2^{poly(N,P)}`, on every circuit of
W, and for each answer a reciprocal scaling D with (i) `|B − B_*| ≤ 2^{−P}` entrywise for a true basis
`B_* = L B_0 D` (L lower triangular, positive diagonal), `|B_*| ≤ 2`, unit vectors of WD have coefficients
≤ `2^{100N²}`; (ii) every max-surplus slot of every circuit has `|(uD)_s| ≥ ‖uD‖∞/3`. Restarts: poly(N,P).
Implementation: grow pivots T; row j of B is the cofactor vector `c_s = det B_0[[j],(T,s)]` (eq. (4.1)) with
entries replaced by `sgn(d_{j−1} c_s)·2^{ρ_s(f,p) − ρ_t(f,p)}` (rounded to `e = 2^{−E}`, E = P+6), where
`ρ_s(f,p) = f_{u(s)} − h p_i` uses compressed log-minors f from Theorem 4 and the pivot t maximizes ρ. The
existence of a single common price lift `p̂` for all cofactor lists is by Lemma 4.1 (projection; a
Frank–Tardos-type linear-type transfer with `M = (k+1)A^{k+1}`). Precision chain [A]: `A = (E+5)2^E`, K least
with `2^K ≥ (N+1)A^{N+1}`, so K ≈ (N+1)(P+6) ≈ 10^4 N^3 bits.

**Theorem 4 (Online compression)** [MS] (`calibration.tex:117-140`, proof `compression.tex`). For an r×d real
matrix and integer K: on request of a minor index u return a rational `f_u` or *restart*; all answers since the
last restart extend to an assignment f on **all** nonzero minors, with common denominator and numerators
≤ `F = 2^{poly(d,K)}`, and `f ∼_{2^K} g` for some g with `‖g − ℓ‖∞ ≤ 2^{−K}` (ℓ = log2|minor|) (eq. (4.3)).
Restarts ≤ poly(d) (Lemma 5.1: a *dissociated* set of log-minors has size < `D = (d+1)^6`, by counting integer
polynomials). Mechanism: keep a dissociated set J; expand `v_J` at LLL-found common scales (Lemma 5.3, simultaneous
Diophantine approximation, `C = 2^{m(m+1)}(2/ε)^{m+1}`); a request succeeds if `v_u` has bounded integer digits
at those scales (eq. (5.2)), else `J ← J ∪ {u}` and restart. Sign tests on logarithms are implemented by
rounded logs when `|ℓ_u| < T` and by exact comparison of products of powers of minors with powers of two
otherwise (§5.5); on rational data the large branch only occurs when the input itself has ≥ T bits.
Lemma 5.4 (Frank–Tardos rounding) is reused by Prop. 10. [A] parameter sizes: with d = 2N slots,
`D = (2N+1)^6`, `log M ≈ (D+1)·2K` ≈ `2·10^4 N^3 (2N+1)^6` bits — about `10^{19}` bits for N = 31. Not
representable.

**Witness/certificate recovery** [MS]: §3.2 "Recovering one circuit" and §3.3 (summarized in §1 step 4/5).
Practical and faithful given any exact side oracle (ALGORITHM_SPECIFICATIONS.md §A.6).

## 4. Section 7 — monotone LCP and convex QP

**Theorem 5 (Monotone LCP)** [MS] (`quadratic.tex:19-25`). `M + Mᵀ ⪰ 0`, arbitrary real `M, q`: deterministic
strongly polynomial algorithm returns `z ≥ 0` with `w = Mz + q ≥ 0`, `zᵀw = 0`, or a certificate `u ≥ 0`,
`Mᵀu ≤ 0`, `qᵀu < 0`. Route: LP feasibility of `{z ≥ 0, Mz + q ≥ 0}` (Cottle: feasible ⇒ solvable); then
pricing on `W = {(z, Mz + αq)}` with the label test strengthened by a rotated second-order-cone constraint
(7.3) and solved by the bit-polynomial convex QP algorithm of Kozlov–Tarasov–Khachiyan after a perspective
transformation; the returned signs say which member of each complementary pair is zero; Theorem 1 then solves
the resulting linear system. Uses the same constants (3.1).

**Corollary 6 (convex QP and affine variational inequalities)** [MS]: strongly polynomial for arbitrary reals;
QP returns optimum + multipliers, or a Farkas certificate, or a descent ray `Ad ≤ 0, Gd = 0, cᵀd < 0` (7.2).
Reduction to LCP with `x = Ru`, `R = [I −I]`, `M = [[RᵀGR, RᵀAᵀ],[−AR, 0]]`, `q = (Rᵀc, b)`.

**Corollary 7 (Lorentz constraints with proportional quadratic parts)** [MS]: feasibility of linear
constraints with one Lorentz constraint, or several whose Hessians span ≤ 1 dimension; exact point in
`a + b√d` form.

Formalization: none of §7 is formalized.

## 5. Theorem 8 — max-norm contraction fixed point approximation

| | |
|---|---|
| Statement | §8 `contractions.tex:21-33` |
| Hypotheses | `f : [−1,1]^n → [−1,1]^n`, `‖f(x)−f(y)‖∞ ≤ (1−γ)‖x−y‖∞`, `γ = 2^{−b}` |
| Input model | oracle: dyadic `x ∈ C`, precision m ↦ dyadic answer with m fractional bits within `2^{−m}` of `f(x)`; n, b, k unary |
| Output | dyadic x with `‖x − v‖∞ ≤ 2^{−k}` (v the fixed point); nonexpansive case (γ = 0 allowed): residual `‖x − f(x)‖∞ ≤ 2^{−k}` |
| Complexity | deterministic bit time poly(n, b, k), counting all oracle bits |
| Formalization | none (Lean has oracle-machine infrastructure in `Contract/`, `Contraction/`, no theorem) |

Proof [MS]: run Theorem 2 with `N = n`, `δ = γε/16`, `R = 2/δ`, `x = δp`; label = sign of
`f(x̃) − x` from `b+k+4` oracle bits at the clipped, δ-rounded `x̃`; the fixed point is one hypothesis with
demands `a_{i,h} = ⌊(h v_i − ε/2)/δ⌋` on all 2n slots; consistency because a coordinate of maximal error moves
by ≥ 7δ toward v. [A] I re-derived the inequality chain (`h(f_i(x) − x_i) ≥ γε/2 − δ = 7δ`; labels need
> 1.5δ) — correct. Inherits Theorem 2's `O(N^60 log(NR))` query count, so a direct implementation is
impractical; the reduction itself (labels from function values) is simple.

**Corollary 9 / Proposition 10** [MS]: exact fixed points of explicit piecewise-affine min/max/affine circuits
with binary rational slopes (polynomial bit time), and with real offsets and a vanishing parameter t (strongly
polynomial; outputs rational functions of t valid for small t > 0), via Etessami–Yannakakis precision, McShane
extension, Frank–Tardos rounding of offsets (Lemma 5.4) and determinant-sign stabilization.

## 6. Theorem 11 — values and optimal policies of turn-based games

| | |
|---|---|
| Statement | §9 `games.tex:49-69` |
| Arena | finite, **explicit**: n states (Max or Min), actions with nonempty finite outcome sets, outcome e → state j(e), reward r_e, probability p_e |
| Objectives | discounted (per-outcome discount `β_e ∈ [0,1)`, payoff `Σ_k r_{e_k} Π_{l<k} β_{e_l}`); priority mean payoff (outcome weight `w_e > 0`, priority `q_e`, least priority seen infinitely often; includes ordinary mean payoff) |
| Output | exact value vector v and a pair of pure positional policies, each guaranteeing v against every (history-dependent, randomized) opponent strategy |
| Two players | step bound polynomial in arena size, discrete data **and transition-probability bit lengths**; probabilities binary rationals; rewards, weights, discounts arbitrary reals |
| One player (MDP) | arbitrary real probabilities; strongly polynomial |
| Deterministic arena | strongly polynomial (one outcome per action), arbitrary real rewards |
| Rational input | polynomial bit complexity |
| Formalization | none (Lean `Games/` contains only rational-recovery and encoding lemmas, no game theorem) |

Consequences claimed [MS] (§9 "Reachability and parity"): **simple stochastic games in polynomial time**;
**parity games** via priority mean payoff with `r_e = 1{q_e even}` (min-parity convention: Max wins iff the least
priority seen infinitely often is even) — deterministic parity and mean-payoff games become strongly
polynomial, stochastic parity polynomial with binary rational probabilities. These would settle long-standing
open problems (mean-payoff/parity/SSG membership in P); they rest on Theorems 2–4, 8, Prop. 10, none formalized.

Route [MS]:
1. *Short slopes* (§9.1): discounted Bellman operator (9.1) as a nonexpansive circuit with binary rational
   slopes and real offsets → Prop. 10; Blackwell-optimal policies via the substitution (9.2)
   `β_e = 1 − w_e t^{q_e}`, `r̃_e = (1−β_e) r_e` and Gimbert–Zielonka's Theorem 6 transfer to priority mean payoff.
2. *MDPs* (§9.2): value = unique minimizer of `min Σ x_i s.t. x ≥ T(x)` by Theorem 1; polynomial-in-t data
   handled by coefficient-wise lexicographic LPs.
3. *Two players, arbitrary discounts* (§9.3): policy guarantees L ≤ v ≤ U from two MDP solves; *clipped
   update* (9.3) `u_i = [ext_a (r_a + B_a y − y_i + P_a u)]_{−H}^{H}` (nonexpansive, only transition
   probabilities in slopes) solved by Prop. 10; three clipped solves plus two more halve the width W; exact
   termination because every positive width is within `2^{p(N)}` of one of ≤ m²+m scales (m = #actions).

[A] Reproduction: 22 game vectors solved by exhaustive positional-strategy enumeration with exact Markov-chain
evaluation, cross-checked by Bellman / gain-bias / parity-region certificates; the paper's own §9.3 example
(`T_A(x)=max{3/4+x_A/2, x_B/2}`, `T_B(x)=min{1+x_B/2, −1/4+x_A/2}`) gives `v = (3/2, 1/2)` with Max staying and
Min moving, as the paper states (`vectors/game-001-*`).

## 7. Corollary 12 — tropical linear feasibility

[MS] (§10 `closing.tex:9-49`). Input: explicit `a_{ri}, b_{ri} ∈ R ∪ {−∞}` (m×n). System
`max_i(a_{ri} + x_i) ≤ max_j(b_{rj} + x_j)` for every row r (empty max = −∞). Output: `x ∈ (R ∪ {−∞})^n` finite at
**every** coordinate that is finite in some solution (a maximum-support solution). Strongly polynomial. Route:
the Akian–Gaubert–Guterman mean-payoff game (Min at coordinates chooses rows with finite a, reward `−a_{ri}`;
Max at rows chooses coordinates with finite b, reward `b_{rj}`; dead ends get self-loops of reward 0 (Min) and
−1 (Max)); coordinate i can be finite iff its game value is ≥ 0; x_i = least weight of a walk from i with Max's
optimal policy fixed (Bellman–Ford). Constant terms: homogenize with one extra coordinate. Note that the
all-(−∞) vector always solves the system, so "infeasible" only makes sense as "no solution finite at a given
coordinate"; CONVENTIONS.md now defines `status: infeasible` as "no solution in R^n" with per-coordinate
certificates (Min positional strategies; see the changelog there). [A] 10 vectors reproduced via the same
game enumeration; x checked by evaluation, −∞ coordinates by a negative-cycle certificate.

## 8. Explicit vs succinct summary (for an explicit-state model checker)

| Result | Polynomial in | Succinct input covered? |
|---|---|---|
| Thm 1 LP | m, n of the explicit matrix (+ bit length for rationals) | No (separation-oracle LP is listed as open, §10) |
| Thm 2 prices | N, log R (online oracle of labels) | N/A (N explicit, unary) |
| Thm 5 / Cor 6 | N / n, m explicit | No |
| Thm 8 contraction | n, b, k with n unary; each query is an explicit n-vector | No: n = number of states |
| Thm 11 games | number of states, actions, outcomes (+ probability bits for 2 players) | No |
| Cor 12 tropical | m, n explicit | No |

For a an explicit-state model checker model whose explicit state graph has `2^{Θ(|program|)}` vertices, all bounds are
`2^{O(|program|)}`. Polynomiality is only usable on an explicit (possibly quotiented/abstracted) graph.

## 9. Errors, gaps and caveats found

1. **No mathematical error found** in the steps I re-derived (Theorem 8 consistency chain; Lemmas 6.1–6.4
   numeric constants; Theorem 1 support bound; Goldman–Tucker system; Lemma 3.1; §9.3 halving radii;
   Corollary 12 certificate direction). The deep parts (Theorems 2–4, Prop. 10, §9.3 scale bound) I did not
   re-prove; Theorems 2–4 are covered by Lean for the rational LP application, the rest are not formalized.
2. **Minor slip, harmless**: Lemma 5.1 (`compression.tex:47`) says subset-product logs differ by
   "more than `2 − Dη`"; the difference of two subset sums of proxies carries error up to `2Dη`, so the bound
   is `2 − 2Dη`. Since `Dη ≤ 2^{−K}/4`, the conclusion "> 1" is unaffected.
3. **Lean output weaker than Theorem 1**: strict complementarity (item 1's `s + y > 0`) is not in the formal
   optimization statement; the ray is normalized to `cᵀv = 1`; `m, n ≥ 1` are required; only Q. The README's
   "strictly complementary pair" claim is manuscript-only.
4. **Real-number / ordered-field model not formalized** although a statement exists
   (`Specification.lean:76`, unproved). Theorem 1 for real data is [MS].
5. **Galactic constants** (not an error, but decisive for implementation): price-search tree `≥ 2^{76}` probes
   at N = 1; calibration precision `P = 10^4 N²` bits; compression coefficient bound `M` with
   `log M ≈ 10^{19}` bits at N = 31. See ALGORITHM_SPECIFICATIONS.md §D.
6. **Exponential-degree predicates**: §10 states that "some comparisons in Section 5 have degree exponential in
   the dimensions" (products of powers of minors). Fine in the BSS model; on rational data bounded by input
   length; but any floating-point emulation is meaningless.
7. **Third-party summaries overstate**: Gil Kalai's post (2026-11-28) calls the games result "strongly
   polynomial ... stochastic zero sum game with perfect information"; the paper claims strongly polynomial only
   for deterministic arenas or one player, and polynomial *bit* time for two-player stochastic games, listing the
   removal of probability bit lengths as open (§10). The community-revised page
   (mathcommunity.github.io/oai-math-revised, "Updated 2026-11-27") records **no** corrections or notes ("No notes
   yet"; "Nobody has checked whether the Lean statements say what the paper claims"). No upstream commits after the
   pin touch the paper or the Lean LP tree (checked `git fetch` on 2026-11-28).
8. **Convention differences to watch**: the paper's parity uses the *least* priority seen infinitely often
   (min-parity); CONVENTIONS.md uses max-parity. Discounted payoff in the paper is unnormalized
   `Σ λ^{k} r_{k+1}`; fixtures follow the paper (changelog in CONVENTIONS.md).

## 10. Reproduction status [A]

- `tools/refsolve.py`: independent exact solvers (FM with Chernikov's rule + exhaustive basis enumeration with a
  strong-duality cross-check; strategy-pair enumeration with exact Markov-chain evaluation and a
  max-min = min-max assertion; AGG reduction).
- `tools/check_certificates.py`: standalone checkers (no shared code), < 100 lines each.
- `tools/gen_vectors.py`: regenerates all 87 vectors (55 LP, 22 games, 10 tropical) and checks each;
  `--verify` re-solves and diffs against the stored files.
- `tools/test_checker.py`: planted-defect test; all 87 certificates pass with `expect` stripped, all 191
  invalidating mutations are rejected.
