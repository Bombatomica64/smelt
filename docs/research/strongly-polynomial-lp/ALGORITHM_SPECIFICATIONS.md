# Algorithm specifications (implementable pseudocode)

Agent A. Faithful to openai/math @ 3344da5 (`build/*.tex`); numbering as in MATHEMATICAL_FOUNDATIONS.md
(§3 LP by pricing, §4 calibration, §5 compression, §6 price search, §7 QP/LCP, §8 contractions, §9 games, §10
tropical). Conventions for inputs/outputs: CONVENTIONS.md. All arithmetic exact over Q (big rationals) unless a
step says "bits" (explicit short rationals built bit by bit).

Legend per subroutine: **[faithful]** = as in the paper; **[practical@30]** = whether an exact big-rational
implementation is practical for n, m ≤ 30 (yes / no / reference-only); **[needs]** = linear-algebra / LP
primitives used.

---------------------------------------------------------------------------------------------------------------

## A. Linear programming pipeline (Theorem 1)

### A.0 Exact linear algebra layer  [practical@30: yes]

The paper's bit bounds (§3.4) rely on two disciplines; implementations must keep both:

1. **Fraction-free determinants.** The paper computes `det` of a k×k rational matrix by clearing all denominators
   (`M = D·B`, D = product of denominators) and using Newton's identities on `tr(M^j)`, returning
   `(k!·c_k, k!·D^k)`. Any exact fraction-free method returns the same rational; use **Bareiss** (practical,
   O(k³) ring ops, intermediates are minors). Do *not* chain unreduced fraction eliminations.
2. **Recompute from the original input.** Every basis/solve inside loops (circuit recovery, restricted
   subspaces) is computed from the original matrix plus a list of zeroed coordinates, never from the previous
   iteration's numbers (§3.4 last paragraph). This keeps the depth of dependent linear algebra constant.

Primitives: `rank(M)` (bordered minors / Bareiss pivoting), `rowBasis(M)`, `nullspaceBasis(M)` (Cramer /
cofactors), `solve(M, v)` (Cramer or Bareiss back-substitution), `det(M)`.

### A.1 Subspaces of an LP (§2.1, §3.3)

```
homogenizedSlack(A ∈ Q^{m×n}, b ∈ Q^m):        # N = m+1 coordinates
    G := rows { (−A[:,j], 0) : j = 1..n } ∪ { (b, 1) }     # C = rowspace(G) = {(αb − Ax, α)}
    Cbasis    := rowBasis(G)                               # dim C = rank A + 1
    Cperp     := nullspaceBasis(G) as rows                 # {(y, −bᵀy) : Aᵀy = 0}
    return (Cbasis, Cperp)
```

### A.2 The side oracle interface  [the seam]

```
side(Cbasis, Cperpbasis, i) -> {+1, −1}
    +1 iff ∃ v ∈ rowspace(Cbasis), v ≥ 0, v_i > 0
    −1 iff ∃ w ∈ rowspace(Cperpbasis), w ≥ 0, w_i > 0          (exactly one holds)
```

This is Lean's `NormalSubspace.Spec` (`NormalSubspace/Spec.lean:18-28`, coordinate 0 after permutation).
Paper implementation: `PricingSide` (A.3). **Reference backend**: decide the LP feasibility
`{ξ : ξ·Cbasis ≥ 0, (ξ·Cbasis)_i ≥ 1}` with any exact solver (exact simplex with Bland's rule, or
Fourier–Motzkin for tiny sizes); label results produced this way `backend = "reference-simplex"`.

### A.3 PricingSide (§3.2 "Testing one side", "Deciding all coordinates")  [practical@30: no]

```
PricingSide(Cbasis, Cperpbasis):                       # decides the side of EVERY coordinate at once
    N  := number of coordinates; slots S := [N] × {+1, −1}
    B0 := blockdiag(Cbasis on positive slots, Cperpbasis on negative slots)   # row basis of W = C × C^⊥
    H  := 2^(100 N²);  ε := H^(−10);  P := 10^4 · N²      # (3.1): 2^(−P) = H^(−100)
    cal := Calibration.init(B0, P)                        # A.4; exposes R = 4F
    loop:
        search := ExtremalPriceSearch.new(N, cal.R)       # §6, B below
        restarted := false
        while search.needsLabels():
            p := search.nextQuery()
            ans := cal.query(p)
            if ans == RESTART: restarted := true; break   # keep cal state, discard search
            z := [ LabelTest(ans.B, i, H, ε) for i in 1..N ]
            search.answer(z)
        if not restarted:
            x := search.result()                          # x ∈ Q^N
            return [ sign(x_i) for i in 1..N ]            # x_i ≠ 0 guaranteed: |x_i| ≥ 1

LabelTest(B, i, H, ε):                                    # (3.2); exact LP feasibility, short rational data
    vars ξ ∈ Q^{rows(B)};  y := ξ·B  (one entry per slot)
    constraints: −H ≤ ξ_k ≤ H;  −ε ≤ y_s ≤ 2 for all slots s;  y_(i,+) ≥ 1/4
    return +1 if feasible else −1
```

Correctness hinges on Lemma 3.1 (midpoint): `Q(y) = Σ_i y_{i+} y_{i−}` is ≤ H^{-1} on the candidate set, so
opposite slots cannot both reach 1/4. **[needs]** one exact LP feasibility per coordinate per query, entries of
B have ~P bits.

### A.4 Calibration (Theorem 3, §4)  [practical@30: no]

```
Calibration.init(B0 (r × 2N), P):
    E := P + 6;  e := 2^(−E);  A := (E+5)·2^E
    K := least integer with 2^K ≥ (N+1)·A^(N+1)
    comp := Compression.init(B0, K)                       # A.5
    R := 4·comp.F
Calibration.query(p ∈ Q^N):
    T := []; d_prev := 1; rows := []
    for j in 1..r:
        c_s := det B0[rows 1..j, cols (T, s)]  for every slot s      # cofactor vector (4.1); 0 if s ∈ T
        for s with c_s ≠ 0:
            f[s] := comp.request(minorIndex(rows 1..j, cols T ∪ {s}))
            if f[s] == RESTART: return RESTART
        ρ_s := f[s] − h_s · p_{i_s}                        # (4.2), slot s = (i_s, h_s)
        t := argmax_s ρ_s   (fixed deterministic tie rule)
        row_j[s] := 0 if c_s == 0
                    else approx_e( sgn(d_prev · c_s) · 2^(ρ_s − ρ_t) )   # 0 when exponent < −E
        rows.append(row_j); d_prev := c_t; T.append(t)
    return B := rows
approx_e(2^w), w ≤ 0: split w = −k + q (k integer, 0 ≤ q < 1); ln2 := Σ_{j=1}^{E+10} 2^(−j)/j;
    2^q := Σ_{j=0}^{E+10} (q·ln2)^j / j!; return 2^(−k)·2^q rounded to the e-grid
```

Sign/zero of every minor `c_s` is exact (A.0). Only short data enter B. **[needs]** up to 2Nr minors per query.

### A.5 Online compression (Theorem 4, §5)  [practical@30: no]

```
Compression.init(B0 (r × d), K):                          # d = 2N
    D := (d+1)^6
    η := 1 / (least power of two ≥ 4·D·2^K)
    A' := 2^K (D+4) / η;  M := (D+1)·A'^(D+1)             # Lemma 5.2
    J := []  (dissociated set);  expand(J)
expand(J):                                                # Lemma 5.3 on w = v_J (proxies)
    m := |J|;  ε' := 1/(100(m+1)M);  C := 2^(m(m+1)) (2/ε')^(m+1);  H' := 100·M·C
    (λ_1..λ_p, z_1..z_p) := Peel(v_J, ε', H')             # scales exceed 100M
    B := 10·M·(m·H' + 3);  F := bound from Lemma 5.2 with U = B^(p+2)/η, max over p ≤ m < D
Compression.request(u):
    v_u := proxy(u)                                        # §5.5, within η of ℓ_u = log2|minor_u|
    for j in 1..p: find the unique integer b_j, |b_j| ≤ m·C, with
         |v_u − Σ_{i≤j} λ_i b_i| ≤ λ_j/(10M)               # (5.2), binary search over an interval < 1
       if none: J.append(u); expand(J); return RESTART
    check |v_u − Σ_{i≤p} λ_i b_i| ≤ m·H' + 2 else (J.append(u); expand(J); return RESTART)
    e_u := residual rounded down to the η-grid
    return f_u := Σ_j B^(p+1−j) b_j + e_u                  # common denominator 1/η
Peel(w ∈ R^m, ε, H):
    w' := w; out := []
    while ‖w'‖∞ > H:
        X := ‖w'‖∞ (signed coordinate chosen by comparisons)
        u := rational vector within ε/(2C) of w'/X (binary search)
        LLL on the lattice {(q·u − z, q/C) : q ∈ Z, z ∈ Z^m} → vector with 1 ≤ q ≤ C, ‖q·w'/X − z‖∞ ≤ ε
        λ := X/q;  w' := w' − λ·z;  out.append(λ, z)
    return out
proxy(u):  (§5.5) z0 := 2^{|ℓ_u|} = |minor| or its inverse; square 2^1, 2^2, 2^4, … up to T; if z0 ≥ 2^T keep
    v_u := ℓ_u symbolically (exact comparisons via products of powers of minors); else integer part by binary
    search, fractional part by Σ_{j ≤ log(1/η)+6} (1 − 1/z)^j / j divided by the same series at 2, rounded to the
    η-grid.
Sign of an integer affine form Σ a_u v_u + a_0: evaluate on proxy bits if all |ℓ_u| < T; otherwise compare
    Π |minor_u|^{a_u'} · 2^{a_0'} with 1 by binary powering (exponents up to 2T²).
```

### A.6 Circuit recovery (§3.2 "Recovering one circuit")  [practical@30: yes, given a side oracle]

```
RecoverCircuit(Cbasis, Cperpbasis, i):                    # returns a nonnegative circuit positive at i
    h := side(Cbasis, Cperpbasis, i)
    (S0, T0) := (Cbasis, Cperpbasis) if h = +1 else (Cperpbasis, Cbasis)    # S0 holds the witness
    Z := []
    for j in 1..N, j ≠ i:
        S' := basis of rowspace(S0) ∩ {v_k = 0 : k ∈ Z ∪ {j}}     # from ORIGINAL S0 and the list (A.0 rule 2)
        T' := basis of rowspace(T0) + span{e_k : k ∈ Z ∪ {j}}      # = (S')^⊥
        if S' ≠ {0} and sideOn(S', T', i) == "witness in S'": Z.append(j)
    L := rowspace(S0) ∩ {v_k = 0 : k ∈ Z}                          # a line (proof in §3.2)
    g := generator of L (Cramer), oriented so g_i > 0;  assert g ≥ 0
    return (h, g)
```

`sideOn(S', T', i)` calls `side` with the pair in the order (positive space, negative space) matching h. N−1 side
calls. Practical: yes (each call is one side decision on ≤ N coordinates).

### A.7 Feasibility and mixed systems (§3.3)  [practical@30: yes, given a side oracle]

```
Feasibility(A, b):                                         # Theorem 1 items for Ax ≤ b
    (C, Cp) := homogenizedSlack(A, b); i := N (homogenizing coordinate)
    (h, g) := RecoverCircuit(C, Cp, i)
    if h = +1:  s := g[1..m]/g_N;  x := any solution of A x = b − s   (consistent by construction)
                return FEASIBLE(x)
    else:       y := g[1..m];  return INFEASIBLE(y)       # y ≥ 0, Aᵀy = 0, bᵀy = −g_N < 0, |supp y| ≤ 1 + rank A
MixedFeasibility(weak rows (A_W, b_W), strict rows (A_S, b_S)):   # homogenize: α ≥ 1, strict slacks ≥ 1
    solve Feasibility on variables (x, α):
        A_W x − α b_W ≤ 0;   A_S x − α b_S ≤ −1;   −α ≤ −1
    if feasible return x/α else return the Farkas certificate (restricted to the original rows as needed)
```

### A.8 LP optimization (proof of Theorem 1)  [practical@30: yes, given a side oracle]

```
SolveLP(A, b, c):
    r1 := Feasibility(A, b);  if INFEASIBLE: return r1
    x0 := r1.x
    r2 := MixedFeasibility(weak: A r ≤ 0, strict: −cᵀ r < 0)
    if feasible: r := r2.x;  return UNBOUNDED(x0, r / (cᵀr))        # normalize cᵀr = 1 (Lean convention)
    # finite optimum: single mixed system, Goldman–Tucker guarantees feasibility
    r3 := MixedFeasibility over (x ∈ Q^n, y ∈ Q^m):
          weak:   A x ≤ b;  −y ≤ 0;  Aᵀy ≤ c;  −Aᵀy ≤ −c;  bᵀy − cᵀx ≤ 0;  cᵀx − bᵀy ≤ 0
          strict: A x − y < b                                           # ⇔ s + y > 0
    return OPTIMAL(x, y, value = cᵀx)                                   # strictly complementary
```

Coordinates of the third system: N = (#rows) + 1 = (m + m + 2n + 2 + m) + 1 = 3m + 2n + 3 before
homogenization of α; this N is what the side oracle sees.

---------------------------------------------------------------------------------------------------------------

## B. Extremal price search (Theorem 2, §6)  [practical@30: no — not even at N = 1]

```
ExtremalPriceSearch(N, R):
    Depth := least positive odd D with (5/4)^D > 2N
    c := 2^(−14); r := 2^19 + 1; η := 1/16
    Experts E (implicit): 4 ordered slots with guessed demands in [−R, R]; plus either threshold 0, or a level
        j ∈ [0, Depth) and a pivot slot with a guessed demand. |E| ≈ (2N)^5 (2R+1)^5 Depth.
    r0 := r + 3072·⌈log2(|E|+1)⌉
    (x, _) := Node(level 0, history [], wealth ≡ 1, probes r0)
    return x
Node(level, history, w, probes):
    if level == Depth: return (median of history, w)
    xs := []
    repeat probes times:
        y  := lexicographically least vertex minimizing Φ_{(1−c)w}(y) = Σ_e (1−c)w_e U_e(y; history)
              # U_e = max(0, max over the expert's 4 options of (guess − τ_e − y_s));
              # τ_e = 0, or the pivot surplus at the level-j proposal (bids only at levels > j)
        (x, w') := Node(level+1, history + [y], c·w, r)
        z  := LABELS(x)                                   # the only external query
        v_i := sgn(x_i − y_i) if x_i ≠ y_i else z_i        # (6.2)
        g_e := least payoff v_s over e's maximizing options (0 for the outside option)
        w_e := (1−c)·w_e·(1 + η g_e) + w'_e               # (6.6)
        xs.append(x)
    return (coordinatewise median of xs, w)
```

Implementation of Φ minimization: experts grouped by (slots, threshold structure); each group is a box of ≤ 5
integer guesses, refined into cells by all comparisons met so far (constant new cuts per probe); counts and
guess-sums per cell by discrete antiderivatives (sums of powers); separation oracle for the epigraph of Φ;
GLS ellipsoid for well-described polyhedra (Theorem 6.4.9 of Grötschel–Lovász–Schrijver); then lexicographic
vertex. All prices are half-integral with magnitude O(Depth·N·R).

[A] Size: probes = r0·r^(Depth−1): N = 1 → Depth 5 → ≈ 2^76; N = 31 → Depth 19 → ≈ 2^342. The constants come
from Lemmas 6.2–6.4 (`1 − 2(1−γ)^4 > 1/8`, `−2η + σr/C ≥ ε` with C = 3125, σ = 1/1024); reducing r or Depth
invalidates the proof. The flat "one expert per hypothesis" market of §6.1 (median of `2 log_{1+η}|hyps| + 1`
rounds, hypotheses ≤ (2R+2)^{2N}) is the only variant executable for toy sizes (N ≤ 2, R ≤ 3) and is useful
only as a semantic test of "consistent hypothesis" bookkeeping.

---------------------------------------------------------------------------------------------------------------

## C. Max-norm contraction fixed point (Theorem 8, §8)  [practical@30: no (inherits B)]

```
ContractionApprox(oracle f, n, b, k):                     # γ = 2^(−b); target ‖x − v‖∞ ≤ 2^(−k)
    ε := 2^(−k); δ := γ ε / 16; R := 2/δ                   # log R = b + k + 5
    LABELS(p) :=                                          # p from the price search, half-integral
        x  := δ·p;  x̃ := round_δ(clip_{[−1,1]^n}(x))
        a  := f.query(x̃, precision b + k + 4)
        return [ sgn(a_i − x_i) for i in 1..n ]   (ties arbitrary)
    p := ExtremalPriceSearch(n, R) with LABELS
    return round_δ(clip(δ·p))
NonexpansiveResidual(f, n, k): run ContractionApprox on g = (1 − ε/2)·f with target ε/4
    (an m-bit query to g = (m+1)-bit query to f, scaled, rounded)
```

Hypothesis used in the proof: demands `a_{i,h} = ⌊(h v_i − ε/2)/δ⌋` on all 2n slots (unknown to the algorithm).
Corollary 9 (exact fixed points of explicit piecewise-affine circuits): run the nonexpansive version to precision
2^(−k) with k from the Etessami–Yannakakis vertex bound, evaluate the circuit exactly at each query, return a
counterexample on any range/nonexpansiveness violation, else select the active pieces at the output point and solve
one LP for an exact fixed point in that cell. Proposition 10 adds Frank–Tardos rounding (Lemma 5.4) of real offsets
and determinant-sign stabilization for a parameter t → 0+, returning rational functions of t via Lagrange
interpolation.

Practical substitute (reference backend): exact Bellman/Banach iteration only when γ is not tiny; for explicit
piecewise-affine maps arising from games, use the game backends of D.

---------------------------------------------------------------------------------------------------------------

## D. Games via the paper's route (Theorem 11, §9)

Arena per CONVENTIONS.md (vertex-owner form). Paper form: actions with outcome sets. Conversion: a player vertex's
outgoing edge = an action with one outcome; a random vertex = one action with outcomes = its edges.

### D.1 One-player (MDP) evaluation by LP (§9.2)  [practical@30: yes with an LP backend]

```
MaxMDPValue(arena with Min fixed or absent, discounts β, rewards r):
    LP:  minimize Σ_i x_i  s.t.  x_i ≥ r_a + B_a x   for every action a at i   (B_a = Σ_e p_e β_e e_{j(e)})
    solve with SolveLP (A.8): value = the unique optimum; best response = any action tight at i
MinMDPValue: maximize Σ x_i s.t. x_i ≤ r_a + B_a x
Mean payoff / priority mean payoff: substitute β_e = 1 − w_e t^{q_e}, r̃_e = (1 − β_e) r_e  (9.2) and solve the
    LP over Q(t) for all small t > 0: unknown polynomial coefficient vectors Y(t), s(t) of degree ≤ mD with
    A(t)Y(t) = s(t)b(t); sign conditions resolved coefficient by coefficient in increasing degree by LP feasibility
    tests (positivity tested by "≥ 1" on homogeneous systems), averaging witnesses (§9.2, 2nd paragraph).
```

### D.2 Two players (§9.3)  [practical@30: outer loop yes; clipped solve no (needs Prop. 10)]

```
SolveGame(arena):
    σ := any Max policy; τ := any Min policy
    loop:
        L := MinMDPValue(arena with σ fixed)        # Max's guarantee, L ≤ v
        U := MaxMDPValue(arena with τ fixed)        # Min's guarantee, v ≤ U
        W := ‖U − L‖∞;  if W == 0: return (v = L, σ, τ)
        y := (L + U)/2
        for H in (W/4, W/8, W/16): (u, ·, ·) := ClippedFixedPoint(y, H); y := y + u     # (9.3), each keeps (9.4)
        H := W/8
        (·, σ, ·) := ClippedFixedPoint(y − H·1, H)   # maximizing actions certify z ≤ T(z): new σ, guarantee ≥ v − W/4
        (·, ·, τ) := ClippedFixedPoint(y + H·1, H)   # minimizing actions: new τ, guarantee ≤ v + W/4
ClippedFixedPoint(y, H):  solve exactly  u_i = clip_{[−H, H]}( ext_{a at i} ( r_a + B_a y − y_i + P_a u ) )
    — nonexpansive piecewise-affine map with slopes P_a (transition probabilities only), real offsets;
    paper: Proposition 10 after scaling by 1/H; return u and the extremizing actions.
```

Termination: W halves each round; exact termination after polynomially many rounds because positive widths lie
within 2^{p(N)} of ≤ m² + m scales (§9.3 "The possible scales"). p is unspecified.

Mean payoff (§9.1, §9.3 last part): run the same loop symbolically over rational functions of t for the
substitution (9.2) (Blackwell-optimal policies), then take values as limits t → 0+ (lowest nonzero
coefficients) and transfer policies by Gimbert–Zielonka Theorem 6. Parity (min-parity, least priority seen
infinitely often even ⇒ Max): r_e := 1{q_e even} with priorities relabeled 1..Q, ordinary priority mean payoff.
Reachability: absorbing target with reward 1, all else 0. CONVENTIONS.md uses max-parity: map priority p to
`2·⌈Pmax/2⌉ + 2 − p` (parity preserved, order reversed) before applying the min-parity route.

**Reference backends (clearly labelled)** for games, to be used instead of D.2's ClippedFixedPoint:
(1) exact strategy iteration (Howard/Hoffman–Karp) with exact MDP evaluation by A.8 for discounted and
stopping stochastic games; (2) for mean payoff, strategy improvement with exact multichain evaluation
(gain/bias) or the discounted reduction with λ close enough to 1 (Zwick–Paterson bound) on rational data;
(3) tiny arenas: positional-strategy enumeration (`tools/refsolve.py`). Every backend must emit the
CONVENTIONS.md certificate so the checker, not the backend, is trusted.

---------------------------------------------------------------------------------------------------------------

## E. Tropical feasibility (Corollary 12, §10)  [practical@30: yes given a mean-payoff backend]

```
TropicalSolve(A, B ∈ (Q ∪ {−∞})^{m×n}):
    game: Min vertex per coordinate i, Max vertex per row r
          i → r  if a_ri finite, weight −a_ri;   r → j  if b_rj finite, weight b_rj
          dead end: self-loop weight 0 (Min) / −1 (Max)
    (v, σ_Max, τ_Min) := solve mean payoff (D)
    F := { i : v_i ≥ 0 }                                  # coordinates finite in some solution
    for i in F: x_i := min( 0, least weight of a walk from i to a coordinate vertex, Max fixed to σ_Max )
                       # Bellman–Ford, ≤ 2(n+m) rounds; no negative cycle is reachable from F
    for i ∉ F: x_i := −∞;  certificate_i := τ_Min restricted to coordinates reachable from i
    return x (finite exactly on F), certificates
Constant terms: add a coordinate x_0 for constants; the original system is feasible iff 0 ∈ F; then subtract x_0.
```

Certificate for `x_i = −∞` in every solution (my formulation, checked by `check_certificates.py`): with Min fixed to
τ, every cycle reachable from i has negative weight (dead-end rows are allowed). Proof: a solution finite at i
yields an infinite walk through finite coordinates along τ whose weights telescope to ≥ x_i − x_j, so some
reachable cycle has weight ≥ 0.

---------------------------------------------------------------------------------------------------------------

## F. Hidden exponentials and huge degrees

| Step | Where | Size with the paper's constants [A] | Exact at n, m ≤ 30? |
|---|---|---|---|
| Price-search tree | §6.4–6.6 | `r0·r^{Depth−1}`, r = 2^19+1: ≥ 2^76 probes at N = 1, ≈ 2^342 at N = 31; `O(N^60 log(NR))` | **no** |
| Expert pool | §6.3 | `≈ (2N)^5 (2R+1)^5 Depth` experts, handled by cells; log R = poly(N, P) | no (via cells, but inside a 2^76 tree) |
| Market minimizer | §6.6 | ellipsoid method for well-described polyhedra per probe | no |
| Calibration precision | (3.1), §4.3 | `P = 10^4 N²` bits (≈ 10^7 bits per entry at N = 31); `K ≈ (N+1)(P+6) ≈ 10^4 N³` | no |
| Compression bounds | §5.2–5.4 | `D = (2N+1)^6` restart bound; `log M ≈ 2K·(D+1)` ≈ 10^19 bits at N = 31; `C = 2^{m(m+1)}(2/ε)^{m+1}`, `F = 2^{poly}` | **no** (numbers not storable) |
| Log sign tests | §5.5 | products of powers of minors with exponents up to `2T²`; §10 notes "degree exponential in the dimensions" | no |
| Label tests | (3.2) | one exact LP per coordinate per query on P-bit data | each yes; the count no |
| Circuit recovery | §3.2 | N side decisions | yes |
| Strict-complementarity system | §3.3 | N = 3m + 2n + 3 coordinates | yes (with a reference side oracle) |
| Game halving loop | §9.3 | `O(p(N))` rounds, p unspecified; 2 MDP LPs + 5 clipped solves per round | outer loop yes; clipped solve no |
| Blackwell/Q(t) arithmetic | §9.1–9.2 | polynomial degrees ≤ mD per coordinate; rational functions in t | yes for small arenas, costly |
| Theorem 8 queries | §8 | `O(n^60 log(nR))`, log R = b + k + 5 | no |
| Tropical reduction | §10 | linear-size game + Bellman–Ford | yes |

## G. Recommended implementable core (for Agents B (Rust) and C (Go))

Implement first, faithfully, with exact big rationals:

1. **A.0** exact linear algebra (Bareiss det, rank, row/null space, Cramer solve; "recompute from original
   input" discipline).
2. **Certificates and checkers** exactly as CONVENTIONS.md (Theorem 1's three outputs including strict
   complementarity and `|supp y| ≤ 1 + rank A`; game and tropical certificates). Port
   `tools/check_certificates.py`; it is the trusted component.
3. **A.1 + A.2** subspace construction and the **side-oracle interface** (mirror Lean's
   `NormalSubspace.Spec`: input row bases of C and C^⊥, output one bit).
4. **A.6, A.7, A.8**: circuit recovery, mixed strict/weak homogenization, SolveLP via the three feasibility
   calls. These are the paper's reductions and are practical.
5. **Reference side backend** (clearly labelled `reference`): exact simplex with Bland's rule (or exact FM for
   tiny instances) deciding `∃v ∈ C, v ≥ 0, v_i ≥ 1`. With it, the whole Theorem 1 output path runs end to end.
6. **D.1** MDP-by-LP; **E** tropical reduction; reachability/parity encodings of §9.
7. Game solving: **reference backends** of D (strategy iteration with exact evaluation; enumeration for tiny
   arenas), emitting certificates. Optionally implement D.2's outer halving loop with ClippedFixedPoint delegated
   to a reference backend (e.g. exact strategy iteration on the clipped game with stop options ±H), labelled as such.

May be implemented later as **parameterized research code**, never on the default path: B (price search) and
A.3–A.5 with the paper's constants exposed as parameters, runnable only with shrunken constants (which voids the
guarantees) on N ≤ 2 for exercising the data flow; C (contractions) on top of it. Any output produced with
non-paper constants must be marked `guarantee: none`.

Substitutable by a clearly labelled reference backend: the side oracle (A.3–A.5 + B), ClippedFixedPoint
(Prop. 10/Cor. 9/Theorem 8), the Q(t) Blackwell machinery (replace by exact strategy iteration with a
sufficiently-close-to-1 discount or direct multichain evaluation), the KTK convex QP label test of §7.

Validation: every implementation runs `vectors/*.json` and passes them through its port of the checker; values
must equal `expect.value` / `expect.values`; certificates may differ when `unique_x`/`unique_y` are false or
several optimal strategies exist (`optimal_positional_strategies` > 1).
