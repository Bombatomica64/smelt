#!/usr/bin/env python3
"""Independent exact reference solvers for the SPLP test vectors (python3 stdlib only).

Nothing here implements the paper's algorithm. These are deliberately naive, exponential-time
methods whose correctness is easy to audit, used only to compute expected answers for tiny inputs:

  LP  (max c^T x s.t. A x <= b, x free)
      * feasibility + Farkas multipliers: Fourier-Motzkin elimination with multiplier tracking
        (Chernikov's redundancy rule), back-substitution for a feasible point;
      * boundedness: Fourier-Motzkin on {A d <= 0, c^T d >= 1};
      * optimum: exhaustive enumeration of primal basic solutions AND of dual basic solutions,
        asserting max primal = min dual (strong duality cross-check);
      * strictly complementary pair (Theorem 1 output form) via the auxiliary programs of the
        paper's proof of Theorem 1 (Section 2.3), each solved by the same enumeration.
  Games (turn-based, max/min/random vertices, edge weights)
      * enumeration of ALL pairs of pure positional strategies, exact evaluation of the resulting
        Markov chain, assertion max_sigma min_tau = min_tau max_sigma (componentwise);
      * certificates: Bellman fixed point (discounted), gain/bias potentials (mean payoff and
        reachability-type objectives), positional regions (parity).
  Tropical feasibility
      * the Akian-Gaubert-Guterman mean-payoff game of Corollary 12, solved by the game
        enumeration above; the solution x is built exactly as in the proof of Corollary 12.

All arithmetic is fractions.Fraction. Every assertion failure is a bug in this file, never a
"numerical" issue.
"""
from fractions import Fraction as F
from itertools import combinations, product

NEG_INF = None  # tropical -infinity


# ----------------------------------------------------------------------------- formatting
def q2s(q):
    """Exact rational -> canonical string ("-3", "7/2")."""
    if q is NEG_INF:
        return "-inf"
    q = F(q)
    return str(q.numerator) if q.denominator == 1 else f"{q.numerator}/{q.denominator}"


def s2q(s):
    if s == "-inf":
        return NEG_INF
    return F(s)


# ----------------------------------------------------------------------------- linear algebra
def rref(M, ncols=None):
    """Reduced row echelon form over Q. Returns (R, pivot_columns)."""
    M = [list(map(F, row)) for row in M]
    rows = len(M)
    cols = ncols if ncols is not None else (len(M[0]) if M else 0)
    piv, r = [], 0
    for c in range(cols):
        p = next((i for i in range(r, rows) if M[i][c] != 0), None)
        if p is None:
            continue
        M[r], M[p] = M[p], M[r]
        inv = 1 / M[r][c]
        M[r] = [v * inv for v in M[r]]
        for i in range(rows):
            if i != r and M[i][c] != 0:
                f = M[i][c]
                M[i] = [a - f * b for a, b in zip(M[i], M[r])]
        piv.append(c)
        r += 1
        if r == rows:
            break
    return M, piv


def rank(M, ncols):
    if not M:
        return 0
    return len(rref(M, ncols)[1])


def solve_particular(M, rhs, n):
    """Some x with M x = rhs (free variables set to 0), or None."""
    if not M:
        return [F(0)] * n
    aug = [list(row) + [b] for row, b in zip(M, rhs)]
    R, piv = rref(aug, n + 1)
    if n in piv:
        return None
    x = [F(0)] * n
    for i, c in enumerate(piv):
        x[c] = R[i][n]
    return x


def nullspace(M, n):
    """Basis of {z : M z = 0} (list of vectors of length n)."""
    if not M:
        return [[F(int(i == j)) for i in range(n)] for j in range(n)]
    R, piv = rref(M, n)
    free = [j for j in range(n) if j not in piv]
    basis = []
    for f in free:
        z = [F(0)] * n
        z[f] = F(1)
        for i, c in enumerate(piv):
            z[c] = -R[i][f]
        basis.append(z)
    return basis


def dot(u, v):
    return sum((a * b for a, b in zip(u, v)), F(0))


def matvec(A, x):
    return [dot(row, x) for row in A]


def transpose(A, n):
    return [[A[i][j] for i in range(len(A))] for j in range(n)]


# ----------------------------------------------------------------------------- Fourier-Motzkin
def fourier_motzkin(A, b):
    """Decide {x : A x <= b}. Returns ('feasible', x) or ('infeasible', y) with y >= 0,
    A^T y = 0, b^T y < 0. Multipliers are tracked over the original rows; Chernikov's rule
    (a row produced after eliminating k variables whose multiplier support exceeds k+1 is
    redundant) keeps the projection exact while bounding growth."""
    m = len(A)
    n = len(A[0]) if m else 0
    rows = []
    seen = set()
    for i in range(m):
        key = (tuple(A[i]), b[i])
        rows.append((list(map(F, A[i])), F(b[i]), {i: F(1)}))
    stages = []
    for k in range(n):
        pos = [r for r in rows if r[0][k] > 0]
        neg = [r for r in rows if r[0][k] < 0]
        new = [r for r in rows if r[0][k] == 0]
        stages.append((pos, neg))
        seen = set()
        for p in pos:
            for q in neg:
                a, c = p[0][k], -q[0][k]
                mult = {}
                for i, v in p[2].items():
                    mult[i] = mult.get(i, F(0)) + c * v
                for i, v in q[2].items():
                    mult[i] = mult.get(i, F(0)) + a * v
                if len(mult) > k + 2:  # Chernikov: k+1 variables eliminated after this step
                    continue
                coeffs = [c * x + a * y for x, y in zip(p[0], q[0])]
                rhs = c * p[1] + a * q[1]
                # normalize by the largest absolute coefficient (or |rhs|) to keep numbers small
                scale = max([abs(v) for v in coeffs] + [abs(rhs), F(0)])
                if scale != 0:
                    coeffs = [v / scale for v in coeffs]
                    rhs = rhs / scale
                    mult = {i: v / scale for i, v in mult.items()}
                key = (tuple(coeffs), rhs)
                if key in seen:
                    continue
                seen.add(key)
                new.append((coeffs, rhs, mult))
        rows = new
    for coeffs, rhs, mult in rows:
        assert all(v == 0 for v in coeffs)
        if rhs < 0:
            y = [mult.get(i, F(0)) for i in range(m)]
            return "infeasible", y
    x = [F(0)] * n
    for k in reversed(range(n)):
        pos, neg = stages[k]
        lo, hi = None, None
        for coeffs, rhs, _ in pos:
            bound = (rhs - sum(coeffs[j] * x[j] for j in range(k + 1, n))) / coeffs[k]
            hi = bound if hi is None else min(hi, bound)
        for coeffs, rhs, _ in neg:
            bound = (rhs - sum(coeffs[j] * x[j] for j in range(k + 1, n))) / coeffs[k]
            lo = bound if lo is None else max(lo, bound)
        assert lo is None or hi is None or lo <= hi, "FM back-substitution failed"
        if (lo is None or lo <= 0) and (hi is None or hi >= 0):
            x[k] = F(0)
        elif lo is not None and lo > 0:
            x[k] = lo
        else:
            x[k] = hi
    assert all(dot(A[i], x) <= b[i] for i in range(m)), "FM point infeasible"
    return "feasible", x


def reduce_farkas_support(A, b, y):
    """Move y within {y>=0, A^T y = 0, b^T y = const} until the vectors (A_i, b_i), i in supp y,
    are linearly independent; then |supp y| <= rank[A b] <= rank A + 1 (Theorem 1, item 3)."""
    n = len(A[0])
    y = list(y)
    while True:
        S = [i for i in range(len(y)) if y[i] > 0]
        cols = [list(A[i]) + [b[i]] for i in S]  # vectors in Q^{n+1}
        M = transpose(cols, n + 1) if cols else []
        ns = nullspace(M, len(S)) if S else []
        if not ns:
            return y
        z = ns[0]
        if not any(v > 0 for v in z):
            z = [-v for v in z]
        t = min(y[S[j]] / z[j] for j in range(len(S)) if z[j] > 0)
        for j, i in enumerate(S):
            y[i] -= t * z[j]
        assert all(v >= 0 for v in y)


# ----------------------------------------------------------------------------- LP
def lp_enum_value(A, b, c):
    """Exhaustive enumeration. Assumes the LP is feasible and bounded. Returns
    (value, x_opt, y_opt) with x a primal basic optimum and y a dual basic optimum; asserts strong
    duality. Primal: all row subsets S of size r=rank A with rank A_S = r; A_S x = b_S.
    Dual: all S of size r; A_S^T y_S = c, y >= 0."""
    m, n = len(A), len(A[0])
    r = rank(A, n)
    if r == 0:
        assert all(v == 0 for v in c)
        return F(0), [F(0)] * n, [F(0)] * m
    best_p, best_x = None, None
    best_d, best_y = None, None
    for S in combinations(range(m), r):
        AS = [A[i] for i in S]
        if rank(AS, n) != r:
            continue
        x = solve_particular(AS, [b[i] for i in S], n)
        if x is not None and all(dot(A[i], x) <= b[i] for i in range(m)):
            v = dot(c, x)
            if best_p is None or v > best_p:
                best_p, best_x = v, x
        ys = solve_particular(transpose(AS, n), c, r)
        if ys is not None and all(v >= 0 for v in ys):
            y = [F(0)] * m
            for j, i in enumerate(S):
                y[i] = ys[j]
            assert matvec(transpose(A, n), y) == list(map(F, c))
            v = dot(b, y)
            if best_d is None or v < best_d:
                best_d, best_y = v, y
    assert best_p is not None and best_d is not None, "enumeration found no basic optimum"
    assert best_p == best_d, f"strong duality violated: {best_p} vs {best_d}"
    return best_p, best_x, best_y


def lp_core(A, b, c):
    """Status and certificates of max c^T x s.t. A x <= b (optimum: basic primal/dual pair)."""
    A = [list(map(F, row)) for row in A]
    b, c = list(map(F, b)), list(map(F, c))
    m, n = len(A), len(A[0])
    r = rank(A, n)
    status, w = fourier_motzkin(A, b)
    if status == "infeasible":
        y = reduce_farkas_support(A, b, w)
        s = dot(b, y)
        y = [v / (-s) for v in y]  # normalize b^T y = -1
        supp = sum(1 for v in y if v != 0)
        assert supp <= r + 1
        # cross-check with enumeration: no basic feasible solution may exist
        for S in combinations(range(m), r):
            AS = [A[i] for i in S]
            if rank(AS, n) == r:
                x = solve_particular(AS, [b[i] for i in S], n)
                assert x is None or not all(dot(A[i], x) <= b[i] for i in range(m))
        if r == 0:
            assert any(v < 0 for v in b)
        return {"status": "infeasible", "y": y, "rank": r, "support": supp}
    x0 = w
    # boundedness: {A d <= 0, -c^T d <= -1}
    st2, d = fourier_motzkin(A + [[-v for v in c]], [F(0)] * m + [F(-1)])
    if st2 == "feasible":
        cd = dot(c, d)
        d = [v / cd for v in d]  # normalize c^T d = 1 (the Lean OptimizationOutput convention)
        # cross-check: dual infeasible
        for S in combinations(range(m), r):
            AS = [A[i] for i in S]
            if r and rank(AS, n) == r:
                ys = solve_particular(transpose(AS, n), c, r)
                assert ys is None or not all(v >= 0 for v in ys)
        return {"status": "unbounded", "x": x0, "d": d, "rank": r}
    value, xb, yb = lp_enum_value(A, b, c)
    return {"status": "optimal", "value": value, "x": xb, "y": yb, "rank": r}


def lp_solve(A, b, c):
    """Full reference solution; an optimum is returned as a strictly complementary pair
    (Theorem 1, item 1) together with uniqueness flags."""
    A = [list(map(F, row)) for row in A]
    b, c = list(map(F, b)), list(map(F, c))
    m, n = len(A), len(A[0])
    core = lp_core(A, b, c)
    if core["status"] != "optimal":
        return core
    value, xb, yb, r = core["value"], core["x"], core["y"], core["rank"]
    # strictly complementary pair (proof of Theorem 1): partition rows into B (slack can be
    # positive at some optimum) and N (slack zero at every optimum).
    Aaux = A + [[-v for v in c]]
    baux = b + [-value]
    Bset, xw, yw = [], [], []
    for i in range(m):
        # maximize slack_i = b_i - A_i x  <=>  maximize (-A_i) x, over the optimal face.
        # May be unbounded when slack_i can be positive (e.g. c = 0); the paper's dual argument
        # is only needed for rows whose maximal slack is 0.
        aux = lp_core(Aaux, baux, [-v for v in A[i]])
        if aux["status"] == "unbounded":
            xi = [p + q for p, q in zip(aux["x"], aux["d"])]  # slack_i grows by 1 along d
            Bset.append(i)
            xw.append(xi)
            continue
        val_i, x_i, y_i = aux["value"], aux["x"], aux["y"]
        slack = b[i] + val_i
        assert slack >= 0
        if slack > 0:
            Bset.append(i)
            xw.append(x_i)
        else:
            u, lam = y_i[:m], y_i[m]
            ue = list(u)
            ue[i] += 1  # A^T (u + e_i) = lam c, b^T (u + e_i) = lam v
            assert matvec(transpose(A, n), ue) == [lam * v for v in c]
            assert dot(b, ue) == lam * value
            yi = [v / lam for v in ue] if lam > 0 else [p + q for p, q in zip(yb, ue)]
            yw.append(yi)
    x = [sum(col) / len(xw) for col in zip(*xw)] if xw else xb
    y = [sum(col) / len(yw) for col in zip(*yw)] if yw else yb
    s = [b[i] - dot(A[i], x) for i in range(m)]
    assert all(v >= 0 for v in s) and all(v >= 0 for v in y)
    assert matvec(transpose(A, n), y) == c and dot(c, x) == value == dot(b, y)
    assert all(si + yi > 0 for si, yi in zip(s, y)), "not strictly complementary"
    N = [i for i in range(m) if i not in Bset]
    AN = [A[i] for i in N]
    unique_x = rank(AN, n) == n
    unique_y = rank(AN, n) == len(N)
    return {"status": "optimal", "value": value, "x": x, "y": y, "rank": r,
            "unique_x": unique_x, "unique_y": unique_y,
            "tight_at_every_optimum": N}


# ----------------------------------------------------------------------------- games
class Arena:
    """Parsed arena. edges[u] = list of (v, weight, prob)."""

    def __init__(self, g):
        self.n = len(g["vertices"])
        self.owner = {}
        self.priority = {}
        for vx in g["vertices"]:
            self.owner[vx["id"]] = vx["owner"]
            self.priority[vx["id"]] = vx.get("priority", 0)
        assert sorted(self.owner) == list(range(self.n))
        self.edges = {u: [] for u in range(self.n)}
        for e in g["edges"]:
            p = F(e["prob"]) if "prob" in e else None
            self.edges[e["from"]].append((e["to"], F(e.get("weight", "0")), p))
        for u in range(self.n):
            assert self.edges[u], f"vertex {u} has no outgoing edge"
            succ = [v for v, _, _ in self.edges[u]]
            assert len(set(succ)) == len(succ), f"parallel edges at {u}"
            if self.owner[u] == "random":
                assert sum(p for _, _, p in self.edges[u]) == 1 and all(p > 0 for _, _, p in self.edges[u])


def reach_transform(ar, target, safety=False):
    """Reachability-type objectives as mean payoff (paper, Section 8 "Reachability and parity").
    reachability / stochastic_reach: every target vertex becomes absorbing (single self-loop,
    weight 1), every other edge gets weight 0, so the mean payoff of a play is the indicator of
    reaching the target. safety (stay inside `target` forever): every vertex outside the safe set
    becomes absorbing with weight 0, every edge leaving a safe vertex gets weight 1."""
    T = set(target)
    new = Arena.__new__(Arena)
    new.n, new.priority = ar.n, ar.priority
    new.owner = dict(ar.owner)
    new.edges = {}
    for u in range(ar.n):
        absorbing = (u not in T) if safety else (u in T)
        if absorbing:
            new.edges[u] = [(u, F(0) if safety else F(1), None)]
            new.owner[u] = "max"  # single choice; owner irrelevant
        else:
            w = F(1) if safety else F(0)
            new.edges[u] = [(v, w, p) for v, _, p in ar.edges[u]]
    return new


def chain(ar, choice):
    """Markov chain (P rows as dicts, expected reward r) for a full positional profile
    choice[u] = successor (player vertices)."""
    P, r = [], []
    for u in range(ar.n):
        if ar.owner[u] == "random":
            row = {v: p for v, _, p in ar.edges[u]}
            rew = sum((p * w for v, w, p in ar.edges[u]), F(0))
        else:
            v = choice[u]
            w = next(w for vv, w, _ in ar.edges[u] if vv == v)
            row, rew = {v: F(1)}, w
        P.append(row)
        r.append(rew)
    return P, r


def solve_linear(M, rhs):
    n = len(M)
    x = solve_particular(M, rhs, n)
    assert x is not None
    return x


def eval_discounted(ar, choice, lam):
    P, r = chain(ar, choice)
    n = ar.n
    M = [[(F(1) if i == j else F(0)) - lam * P[i].get(j, F(0)) for j in range(n)] for i in range(n)]
    return solve_linear(M, r)


def bottom_classes(P, n):
    """Closed communicating classes (bottom SCCs) of the chain graph."""
    reach = []
    for s in range(n):
        seen, stack = {s}, [s]
        while stack:
            u = stack.pop()
            for v in P[u]:
                if v not in seen:
                    seen.add(v)
                    stack.append(v)
        reach.append(seen)
    classes, done = [], set()
    for s in range(n):
        if s in done:
            continue
        if all(s in reach[t] for t in reach[s]):  # s is recurrent: everything it reaches returns
            cls = sorted(reach[s])
            classes.append(cls)
            done |= set(cls)
    return classes


def eval_limit(ar, choice, class_value):
    """Generic limiting value of a finite Markov chain: each bottom class C gets class_value(C, P, r)
    and transient states average by absorption probabilities."""
    P, r = chain(ar, choice)
    n = ar.n
    classes = bottom_classes(P, n)
    val = [None] * n
    for C in classes:
        gC = class_value(C, P, r)
        for i in C:
            val[i] = gC
    T = [i for i in range(n) if val[i] is None]
    if T:
        idx = {i: k for k, i in enumerate(T)}
        M = [[(F(1) if i == j else F(0)) - P[i].get(j, F(0)) for j in T] for i in T]
        rhs = [sum((p * val[j] for j, p in P[i].items() if j not in idx), F(0)) for i in T]
        xs = solve_linear(M, rhs)
        for i in T:
            val[i] = xs[idx[i]]
    return val


def class_gain(C, P, r):
    """Mean payoff of a recurrent class: stationary distribution pi, gain pi . r."""
    k = len(C)
    idx = {i: t for t, i in enumerate(C)}
    # pi (P_C - I) = 0, sum pi = 1  ->  (P_C - I)^T pi = 0
    M = [[P[C[j]].get(C[i], F(0)) - (F(1) if i == j else F(0)) for j in range(k)] for i in range(k)]
    M.append([F(1)] * k)
    pi = solve_particular(M, [F(0)] * k + [F(1)], k)
    assert pi is not None and all(p >= 0 for p in pi)
    return sum((pi[idx[i]] * r[i] for i in C), F(0))


def class_parity(prio):
    return lambda C, P, r: F(1) if max(prio[i] for i in C) % 2 == 0 else F(0)


def strategies(ar, who):
    verts = [u for u in range(ar.n) if ar.owner[u] == who]
    opts = [[v for v, _, _ in ar.edges[u]] for u in verts]
    for pick in product(*opts):
        yield dict(zip(verts, pick))


def game_solve(g):
    """Values and all optimal positional strategies by exhaustive enumeration."""
    ar = Arena(g)
    obj = g["objective"]
    work = ar
    if obj in ("reachability", "stochastic_reach"):
        work = reach_transform(ar, g["target"])
    elif obj == "safety":
        work = reach_transform(ar, g["target"], safety=True)
    if obj == "discounted":
        lam = F(g["lambda"])
        assert 0 < lam < 1
        ev = lambda ch: eval_discounted(work, ch, lam)
    elif obj == "parity":
        ev = lambda ch: eval_limit(work, ch, class_parity(work.priority))
    else:
        ev = lambda ch: eval_limit(work, ch, class_gain)
    S = list(strategies(work, "max"))
    T = list(strategies(work, "min"))
    table = {}
    for i, s in enumerate(S):
        for j, t in enumerate(T):
            table[i, j] = ev({**s, **t})
    n = work.n
    low = [[min(table[i, j][u] for j in range(len(T))) for u in range(n)] for i in range(len(S))]
    up = [[max(table[i, j][u] for i in range(len(S))) for u in range(n)] for j in range(len(T))]
    vlow = [max(low[i][u] for i in range(len(S))) for u in range(n)]
    vup = [min(up[j][u] for j in range(len(T))) for u in range(n)]
    assert vlow == vup, f"no positional saddle point: {vlow} vs {vup}"
    opt_max = [S[i] for i in range(len(S)) if low[i] == vlow]
    opt_min = [T[j] for j in range(len(T)) if up[j] == vup]
    assert opt_max and opt_min, "no uniformly optimal positional strategy"
    return work, vlow, opt_max, opt_min


def game_certificate(work, g, v, smax, smin):
    obj = g["objective"]
    if obj == "discounted":
        return {"kind": "bellman"}
    if obj == "parity":
        return {"kind": "parity_regions"}
    hL = bias_potential(work, v, smax, lower=True)
    hU = bias_potential(work, v, smin, lower=False)
    return {"kind": "gain_bias", "h_lower": hL, "h_upper": hU}


def actions(work, fixed, lower):
    """Actions of the one-player MDP obtained by fixing `fixed` (Max's strategy when lower, Min's
    otherwise): yields (i, P_a as dict, r_a)."""
    for i in range(work.n):
        o = work.owner[i]
        if o == "random":
            yield i, {v: p for v, _, p in work.edges[i]}, sum((p * w for v, w, p in work.edges[i]), F(0))
        elif (o == "max") == lower and i in fixed:
            v = fixed[i]
            yield i, {v: F(1)}, next(w for vv, w, _ in work.edges[i] if vv == v)
        else:
            for v, w, _ in work.edges[i]:
                yield i, {v: F(1)}, w


def bias_potential(work, v, fixed, lower):
    """Find h with  v_i + h_i <= r_a + P_a h  (lower; >= for upper) for every action a of the
    one-player MDP with `fixed` imposed. Classical multichain LP (Denardo-Fox / Hordijk-Kallenberg):
    such h exists because v is that MDP's optimal gain. Construction: h = h0 + M v, where h0 solves
    the inequalities on v-conserving actions (P_a v = v_i) by Fourier-Motzkin, and M absorbs the
    strictly v-increasing (decreasing) actions."""
    n = work.n
    sgn = F(1) if lower else F(-1)
    acts = list(actions(work, fixed, lower))
    cons, rest = [], []
    for i, Pa, ra in acts:
        Pv = sum((p * v[j] for j, p in Pa.items()), F(0))
        d = sgn * (Pv - v[i])
        assert d >= 0, "gain inequality violated: v is not the value of this MDP"
        (cons if d == 0 else rest).append((i, Pa, ra, d))
    # h0_i - P_a h0 <= r_a - v_i   (lower)   /   -(h0_i - P_a h0) <= -(r_a - v_i)   (upper)
    A, b = [], []
    for i, Pa, ra, _ in cons:
        row = [F(0)] * n
        row[i] += 1
        for j, p in Pa.items():
            row[j] -= p
        A.append([sgn * x for x in row])
        b.append(sgn * (ra - v[i]))
    if A:
        st, h0 = fourier_motzkin(A, b)
        assert st == "feasible", "bias system infeasible: v is not the value"
    else:
        h0 = [F(0)] * n
    M = F(0)
    for i, Pa, ra, d in rest:
        need = sgn * (v[i] + h0[i] - ra - sum((p * h0[j] for j, p in Pa.items()), F(0)))
        if need > 0:
            M = max(M, need / d)
    h = [h0[i] + M * v[i] for i in range(n)]
    for i, Pa, ra in acts:
        lhs = v[i] + h[i]
        rhs = ra + sum((p * h[j] for j, p in Pa.items()), F(0))
        assert (lhs <= rhs) if lower else (lhs >= rhs)
    return h


# ----------------------------------------------------------------------------- tropical
def tropical_game(Am, Bm):
    """AGG game of Corollary 12. Vertices 0..n-1: coordinates (Min); n..n+m-1: rows (Max).
    Coordinate i -> row r (r with a_ri finite), reward -a_ri; row r -> coordinate j (b_rj finite),
    reward b_rj. A vertex with no move gets a self-loop: reward 0 (Min) / -1 (Max)."""
    m, n = len(Am), len(Am[0])
    verts = [{"id": i, "owner": "min"} for i in range(n)] + [{"id": n + r, "owner": "max"} for r in range(m)]
    edges = []
    for i in range(n):
        rs = [r for r in range(m) if Am[r][i] is not NEG_INF]
        if not rs:
            edges.append({"from": i, "to": i, "weight": "0"})
        for r in rs:
            edges.append({"from": i, "to": n + r, "weight": q2s(-Am[r][i])})
    for r in range(m):
        js = [j for j in range(n) if Bm[r][j] is not NEG_INF]
        if not js:
            edges.append({"from": n + r, "to": n + r, "weight": "-1"})
        for j in js:
            edges.append({"from": n + r, "to": j, "weight": q2s(Bm[r][j])})
    return {"kind": "game", "objective": "meanpayoff", "vertices": verts, "edges": edges}


def tropical_solve(Am, Bm):
    m, n = len(Am), len(Am[0])
    g = tropical_game(Am, Bm)
    work, v, opt_max, opt_min = game_solve(g)
    sigma, tau = opt_max[0], opt_min[0]
    finite = [v[i] >= 0 for i in range(n)]
    # x_i = least weight of a walk from i ending at a coordinate (empty walk allowed), Max fixed to
    # sigma, Min free; Bellman-Ford over the finite region (no negative cycle can be reached).
    INF = None
    x = []
    for s in range(n):
        if not finite[s]:
            x.append(NEG_INF)
            continue
        dist = {s: F(0)}
        for _ in range(2 * (n + m) + 2):
            changed = False
            for u in list(dist):
                if u < n:
                    succ = [(n + r, -Am[r][u]) for r in range(m) if Am[r][u] is not NEG_INF]
                else:
                    r = u - n
                    succ = [(sigma[u], Bm[r][sigma[u]])] if sigma.get(u, u) != u else []
                for w, c in succ:
                    if w not in dist or dist[u] + c < dist[w]:
                        dist[w] = dist[u] + c
                        changed = True
            if not changed:
                break
        assert not changed, "negative cycle reachable from a nonnegative-value coordinate"
        x.append(min(dist[u] for u in dist if u < n))
    # verify all rows
    for r in range(m):
        lhs = max((Am[r][i] + x[i] for i in range(n) if Am[r][i] is not NEG_INF and x[i] is not NEG_INF), default=NEG_INF)
        rhs = max((Bm[r][j] + x[j] for j in range(n) if Bm[r][j] is not NEG_INF and x[j] is not NEG_INF), default=NEG_INF)
        assert lhs is NEG_INF or (rhs is not NEG_INF and lhs <= rhs), f"row {r} violated"
    certs = {}
    for i in range(n):
        if not finite[i]:
            certs[str(i)] = {str(k): tau[k] - n for k in range(n) if k in tau and tau[k] >= n}
    return finite, x, certs, v
