#!/usr/bin/env python3
"""Regenerate ~/scratch/splp/spec/vectors/*.json and machine-check every vector.

  python3 -I gen_vectors.py            # regenerate all vectors, then check each one
  python3 -I gen_vectors.py --verify   # re-solve, compare with the stored files, check (no writes)

Expected answers come from refsolve.py (Fourier-Motzkin + exhaustive enumeration, strategy-pair
enumeration); every written "expect" block is then validated by the standalone
check_certificates.py, which shares no code with the solver.
"""
import json
import os
import sys
from fractions import Fraction as F

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import refsolve as R  # noqa: E402
import check_certificates as C  # noqa: E402

OUT = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "vectors")
q = R.q2s


def nonneg(n):
    return [[-1 if j == i else 0 for j in range(n)] for i in range(n)], [0] * n


def eq_pair(row, rhs):
    return [row, [-v for v in row]], [rhs, -rhs]


LPS = []


def lp(name, A, b, c, tags, notes=""):
    LPS.append((name, [[F(v) for v in r] for r in A], [F(v) for v in b], [F(v) for v in c], tags, notes))


# ---------------------------------------------------------------- LP instances
N2A, N2b = nonneg(2)
N3A, N3b = nonneg(3)
N4A, N4b = nonneg(4)
lp("2d-unique-vertex", [[1, 2], [3, 1]] + N2A, [4, 6] + N2b, [1, 1], ["optimal", "unique"])
lp("2d-unit-box", [[1, 0], [0, 1]] + N2A, [1, 1] + N2b, [1, 1], ["optimal", "unique"])
lp("2d-degenerate-vertex", [[1, 0], [0, 1], [1, 1]] + N2A, [1, 1, 2] + N2b, [1, 1],
   ["optimal", "degenerate", "dual-nonunique"], "three constraints tight at the optimum (1,1) in R^2")
lp("2d-optimal-edge", [[1, 1]] + N2A, [1] + N2b, [1, 1], ["optimal", "primal-nonunique"])
lp("2d-both-nonunique", [[1, 1], [2, 2]] + N2A, [1, 2] + N2b, [1, 1],
   ["optimal", "primal-nonunique", "dual-nonunique", "redundant"])
lp("2d-infeasible-triangle", [[1, 1], [-1, 0], [0, -1]], [1, -1, -1], [1, 0],
   ["infeasible", "support=rank+1"])
lp("1d-infeasible", [[1], [-1]], [0, -1], [1], ["infeasible"])
lp("1d-zero-row-infeasible", [[0]], [-1], [1], ["infeasible", "rank-0"], "A = 0, rank 0, support 1")
lp("1d-zero-row-unbounded", [[0]], [1], [1], ["unbounded", "rank-0"])
lp("1d-zero-row-c0", [[0]], [1], [0], ["optimal", "rank-0", "feasibility"])
lp("1d-single-bound", [[1]], [3], [1], ["optimal", "unique"])
lp("1d-single-bound-c0", [[1]], [3], [0], ["optimal", "feasibility", "primal-nonunique"])
lp("2d-unbounded", [[-1, 0], [0, -1], [-1, 1]], [0, 0, 1], [1, 0], ["unbounded"])
lp("2d-unbounded-free-variable", [[0, 1]], [1], [1, 0], ["unbounded", "rank-deficient"])
lp("2d-rank-deficient-bounded", [[1, 1], [-1, -1]], [3, 0], [1, 1],
   ["optimal", "rank-deficient", "lineality", "primal-nonunique"], "lineality space spanned by (1,-1)")
lp("2d-rank-deficient-unbounded", [[1, 1], [-1, -1]], [3, 0], [1, 0],
   ["unbounded", "rank-deficient", "lineality"], "c not in the row space of A")
lp("2d-redundant-duplicates", [[1, 2], [1, 2], [2, 4], [3, 1], [6, 2]] + N2A, [4, 4, 8, 6, 12] + N2b, [1, 1],
   ["optimal", "redundant", "dual-nonunique"])
lp("2d-redundant-implied", [[1, 0], [0, 1], [1, 1], [1, -1]] + N2A, [1, 1, 10, 5] + N2b, [2, 1],
   ["optimal", "redundant", "unique"])
A, b = eq_pair([1, 1, 1], 1)
lp("3d-simplex-equality", A + N3A, b + N3b, [2, 3, 1], ["optimal", "equality-pair", "unique"])
lp("3d-simplex-equality-tie", A + N3A, b + N3b, [3, 3, 1], ["optimal", "equality-pair", "primal-nonunique"])
lp("2d-feasibility-interior", [[1, 1], [-1, 2], [1, -3]] + N2A, [4, 2, 3] + N2b, [0, 0],
   ["optimal", "feasibility", "c=0"])
A, b = eq_pair([1, 1], 1)
lp("2d-feasibility-equality", A + N2A, b + N2b, [0, 0], ["optimal", "feasibility", "c=0", "equality-pair"],
   "strict complementarity forces y > 0 on the equality pair")
lp("3d-feasibility-infeasible", [[1, 1, 1], [-1, 0, 0], [0, -1, 0], [0, 0, -1]], [2, -1, -1, -1], [0, 0, 0],
   ["infeasible", "feasibility", "support=rank+1"])
lp("4d-infeasible-support-5", [[1, 1, 1, 1]] + [[-1 if j == i else 0 for j in range(4)] for i in range(4)],
   [3, -1, -1, -1, -1], [1, 2, 3, 4], ["infeasible", "support=rank+1"], "Farkas support exactly rank A + 1 = 5")
T = 10 ** 30
lp("2d-huge-coefficients", [[T, 1], [1, T]] + N2A, [T + 1, T + 1] + N2b, [T, T - 1], ["optimal", "huge"])
lp("2d-tiny-coefficients", [[F(1, T), 1], [1, F(1, T)]] + N2A, [1, 1] + N2b, [1, F(1, T)], ["optimal", "tiny"])
lp("2d-mixed-scale", [[T, F(1, T)], [F(1, T), T], [1, 1]] + N2A, [T, T, F(3, 2)] + N2b, [1, 2],
   ["optimal", "huge", "tiny", "mixed-scale"])
lp("3d-mixed-signs", [[1, -2, 3], [-4, 1, 2], [2, 3, -1], [-1, -1, -1], [1, 1, -5]], [6, 5, 7, 4, 3], [1, 1, 1],
   ["optimal", "mixed-signs"])
lp("4d-mixed-signs", [[2, -1, 0, 3], [-1, 3, -2, 1], [1, 1, 1, 1], [0, -2, 3, -1], [-3, 0, 1, 2]] + N4A,
   [7, 5, 6, 4, 3] + N4b, [3, -1, 2, 1], ["optimal", "mixed-signs"])
lp("4d-unbounded", [[1, -1, 0, 0], [0, 1, -1, 0], [0, 0, 1, -1]] + N4A, [1, 1, 1] + N4b, [0, 0, 0, 1],
   ["unbounded"])
lp("3d-klee-minty", [[1, 0, 0], [4, 1, 0], [8, 4, 1]] + N3A, [5, 25, 125] + N3b, [4, 2, 1],
   ["optimal", "klee-minty", "unique"])
lp("4d-klee-minty", [[1, 0, 0, 0], [4, 1, 0, 0], [8, 4, 1, 0], [16, 8, 4, 1]] + N4A, [5, 25, 125, 625] + N4b,
   [8, 4, 2, 1], ["optimal", "klee-minty", "unique"])
lp("4d-beale-cycling", [[F(1, 4), -8, -1, 9], [F(1, 2), -12, F(-1, 2), 3], [0, 0, 1, 0]] + N4A, [0, 0, 1] + N4b,
   [F(3, 4), -20, F(1, 2), -6], ["optimal", "degenerate", "beale"],
   "Beale's example on which Dantzig's rule cycles; objective negated to maximize")
u = F(1, 2 ** 40)
A, b = eq_pair([1, 0, 1, u], 1)
A2, b2 = eq_pair([0, 1, u, 1], 1)
lp("4d-paper-circuit-imbalance", A + A2 + N4A, b + b2 + N4b, [0, 0, 1, 1],
   ["optimal", "circuit-imbalance", "paper-example"],
   "standard form A x = (1,1), x >= 0 with A = [[1,0,1,u],[0,1,u,1]], u = 2^-40 (Section 1.2)")
lp("1d-tiny-farkas-entry", [[1], [F(-1, 2 ** 40)]], [-1, F(1, 2 ** 41)], [0],
   ["infeasible", "tiny-witness-entry"], "the unique minimal Farkas multiplier has entry ratio 2^-40")
lp("3d-degenerate-pyramid", [[1, 0, 1], [-1, 0, 1], [0, 1, 1], [0, -1, 1], [0, 0, -1]], [1, 1, 1, 1, 0],
   [0, 0, 1], ["optimal", "degenerate", "dual-nonunique"], "apex (0,0,1) lies on four facets")
lp("2d-negative-objective", [[1, 1], [1, -1]] + N2A, [5, 1] + N2b, [-1, -2], ["optimal", "unique"])
lp("3d-square-equality-system", eq_pair([2, 1, 0], 3)[0] + eq_pair([0, 1, 1], 2)[0] + eq_pair([1, 0, 1], 4)[0],
   eq_pair([2, 1, 0], 3)[1] + eq_pair([0, 1, 1], 2)[1] + eq_pair([1, 0, 1], 4)[1], [1, 1, 1],
   ["optimal", "equality-pair", "unique"])
lp("2d-huge-rhs", [[1, 1], [1, -1]] + N2A, [T, 1] + N2b, [1, 2], ["optimal", "huge"])
lp("3d-messy-rationals", [[F(1, 7), F(2, 11), F(3, 13)], [F(5, 13), F(-1, 7), F(1, 11)], [F(-2, 11), F(4, 13), F(1, 7)]] + N3A,
   [1, F(1, 2), F(1, 3)] + N3b, [F(1, 3), F(1, 5), F(1, 7)], ["optimal", "rationals"])
lp("2d-zero-objective-unbounded-region", [[-1, 0], [0, -1]], [0, 0], [0, 0],
   ["optimal", "feasibility", "c=0"], "unbounded feasible region but c = 0: optimal, value 0")
for k in (1, 8, 32, 64, 128, 256):  # same dimensions, growing bit length
    p = 2 ** k
    lp(f"2d-bits-{k:03d}-optimal", [[1, p], [p + 1, 1]] + N2A, [p + 3, p + 5] + N2b, [3, 2],
       ["optimal", "bit-growth"], f"same shape for k in 1..256; entries ~2^{k}")
for k in (1, 16, 64, 200):
    g = F(1, 2 ** k)
    lp(f"2d-bits-{k:03d}-infeasible-gap", [[-1, 0], [0, -1], [1, 1]], [F(-1, 2), -(F(1, 2) + g), 1], [1, 1],
       ["infeasible", "bit-growth", "tiny-gap"], f"infeasible by a gap of 2^-{k}")
    lp(f"2d-bits-{k:03d}-feasible-sliver", [[-1, 0], [0, -1], [1, 1]], [F(-1, 2), -(F(1, 2) - g), 1], [1, 1],
       ["optimal", "bit-growth", "tiny-gap"], f"feasible sliver of width 2^-{k}")


# ---------------------------------------------------------------- game instances
GAMES = []


def game(name, objective, owners, edges, tags, notes="", **extra):
    verts = []
    for i, o in enumerate(owners):
        if isinstance(o, tuple):
            verts.append({"id": i, "owner": o[0], "priority": o[1]})
        else:
            verts.append({"id": i, "owner": o})
    es = []
    for e in edges:
        d = {"from": e[0], "to": e[1], "weight": q(F(e[2]))}
        if len(e) > 3:
            d["prob"] = q(F(e[3]))
        es.append(d)
    g = {"kind": "game", "name": name, "objective": objective, "vertices": verts, "edges": es}
    g.update(extra)
    GAMES.append((g, tags, notes))


paper2 = [(0, 0, F(3, 4)), (0, 1, 0), (1, 1, 1), (1, 0, F(-1, 4))]
game("discounted-paper-two-state", "discounted", ["max", "min"], paper2, ["discounted", "paper-example"],
     "Section 8.3 example: fixed point v = (3/2, 1/2), Max stays, Min moves", **{"lambda": "1/2"})
game("meanpayoff-paper-two-state", "meanpayoff", ["max", "min"], paper2, ["meanpayoff", "paper-example"])
cyc = [(0, 1, 2), (0, 2, -1), (1, 0, 3), (1, 3, -2), (2, 2, 1), (2, 3, 0), (3, 0, 5), (3, 3, -1)]
for lam in ("1/2", "999/1000", "9999/10000"):
    game(f"discounted-4-lambda-{lam.replace('/', 'over')}", "discounted", ["max", "min", "max", "min"], cyc,
         ["discounted", "lambda-near-1" if lam != "1/2" else "lambda-small"], **{"lambda": lam})
game("meanpayoff-4", "meanpayoff", ["max", "min", "max", "min"], cyc, ["meanpayoff", "blackwell-limit"],
     "mean-payoff limit of the discounted-4 family")
game("meanpayoff-6-mixed-values", "meanpayoff", ["max", "min", "max", "min", "max", "min"],
     [(0, 0, 2), (0, 1, 0), (1, 2, 0), (1, 0, -1), (2, 2, -1), (2, 3, -3), (3, 3, 1), (3, 2, 0),
      (4, 1, 5), (4, 5, 0), (5, 5, -2), (5, 4, 1)], ["meanpayoff", "deterministic"],
     "values 2, -1, -1, -1, -1, -2: a positive self-loop, a negative trap, a forced -2 loop")
game("meanpayoff-ties", "meanpayoff", ["max", "max", "min", "min"],
     [(0, 1, 0), (0, 2, 0), (1, 3, 1), (1, 0, 1), (2, 3, 1), (2, 0, 1), (3, 0, 1), (3, 1, 1)],
     ["meanpayoff", "ties", "multiple-optimal-strategies"], "cycle means 1/2, 2/3 and 1; value 2/3 everywhere; Min has two optimal positional strategies")
game("meanpayoff-mdp-one-player", "meanpayoff", ["max"] * 4,
     [(0, 1, 1), (0, 2, 0), (1, 0, 1), (1, 3, 2), (2, 2, F(3, 2)), (3, 1, 0), (3, 3, F(5, 4))],
     ["meanpayoff", "one-player"])
game("meanpayoff-stochastic", "meanpayoff", ["max", "random", "min", "random", "max"],
     [(0, 1, 1), (0, 2, 0), (1, 0, 2, F(1, 3)), (1, 3, -1, F(2, 3)), (2, 3, 3), (2, 4, -2), (3, 4, 1, F(1, 2)),
      (3, 2, 0, F(1, 2)), (4, 4, F(1, 2)), (4, 0, 0)], ["meanpayoff", "stochastic"])
game("discounted-stochastic", "discounted", ["max", "random", "min", "random", "max"],
     [(0, 1, 1), (0, 2, 0), (1, 0, 2, F(1, 3)), (1, 3, -1, F(2, 3)), (2, 3, 3), (2, 4, -2), (3, 4, 1, F(1, 2)),
      (3, 2, 0, F(1, 2)), (4, 4, F(1, 2)), (4, 0, 0)], ["discounted", "stochastic"], **{"lambda": "9/10"})
game("discounted-stochastic-lambda-999", "discounted", ["max", "random", "min", "random", "max"],
     [(0, 1, 1), (0, 2, 0), (1, 0, 2, F(1, 3)), (1, 3, -1, F(2, 3)), (2, 3, 3), (2, 4, -2), (3, 4, 1, F(1, 2)),
      (3, 2, 0, F(1, 2)), (4, 4, F(1, 2)), (4, 0, 0)], ["discounted", "stochastic", "lambda-near-1"],
     **{"lambda": "999/1000"})
# Blackwell switch: short-run reward vs long-run reward
bw = [(0, 1, 10), (0, 2, 0), (1, 1, 0), (2, 2, 1)]
game("discounted-blackwell-switch-lambda-1over2", "discounted", ["max", "max", "max"], bw,
     ["discounted", "blackwell"], "lambda=1/2: take the 10 now", **{"lambda": "1/2"})
game("discounted-blackwell-switch-lambda-99over100", "discounted", ["max", "max", "max"], bw,
     ["discounted", "blackwell"], "lambda=99/100: prefer the reward-1 loop forever", **{"lambda": "99/100"})
game("stochreach-condon-cycle", "stochastic_reach", ["max", "random", "min", "random", "max", "min"],
     [(0, 1, 0), (0, 2, 0), (1, 0, 0, F(1, 2)), (1, 4, 0, F(1, 4)), (1, 5, 0, F(1, 4)), (2, 3, 0), (2, 0, 0),
      (3, 4, 0, F(1, 3)), (3, 0, 0, F(2, 3)), (4, 4, 0), (5, 5, 0)], ["stochastic_reach", "non-stopping"],
     "target 4, trap 5; the play 0->2->0 never stops (not a stopping game); value 1/2 at 0", target=[4])
game("stochreach-fractions", "stochastic_reach", ["random", "max", "min", "random", "max", "min"],
     [(0, 1, 0, F(1, 3)), (0, 2, 0, F(2, 3)), (1, 3, 0), (1, 5, 0), (2, 3, 0), (2, 4, 0), (3, 4, 0, F(1, 4)),
      (3, 0, 0, F(1, 2)), (3, 5, 0, F(1, 4)), (4, 4, 0), (5, 5, 0)], ["stochastic_reach"], target=[4])
game("stochreach-value-regions", "stochastic_reach", ["max", "min", "random", "max", "random", "min"],
     [(0, 1, 0), (0, 2, 0), (1, 0, 0), (1, 5, 0), (2, 3, 0, F(1, 2)), (2, 5, 0, F(1, 2)), (3, 3, 0),
      (3, 4, 0), (4, 3, 0, F(3, 4)), (4, 0, 0, F(1, 4)), (5, 5, 0)], ["stochastic_reach", "value-0-1-and-fraction"],
     target=[3])
game("reachability-attractor", "reachability", ["max", "min", "max", "min", "max", "min"],
     [(0, 1, 0), (0, 2, 0), (1, 3, 0), (1, 4, 0), (2, 5, 0), (2, 0, 0), (3, 3, 0), (4, 3, 0), (4, 1, 0),
      (5, 5, 0), (5, 0, 0)], ["reachability", "deterministic"], "attractor = {0,1,2,3,4}; Min escapes at 5",
     target=[3])
game("safety-deterministic", "safety", ["max", "min", "max", "min", "max"],
     [(0, 1, 0), (0, 2, 0), (1, 0, 0), (1, 3, 0), (2, 2, 0), (2, 4, 0), (3, 3, 0), (4, 0, 0), (4, 3, 0)],
     ["safety", "deterministic"], target=[0, 1, 2, 4])
game("parity-5", "parity", [("max", 1), ("min", 2), ("max", 3), ("min", 0), ("max", 4)],
     [(0, 1, 0), (0, 2, 0), (1, 0, 0), (1, 3, 0), (2, 2, 0), (2, 4, 0), (3, 3, 0), (3, 0, 0), (4, 1, 0)],
     ["parity", "deterministic"], "max-parity convention (CONVENTIONS.md)")
game("parity-7", "parity", [("max", 0), ("min", 1), ("max", 2), ("min", 3), ("max", 4), ("min", 1), ("max", 3)],
     [(0, 1, 0), (0, 2, 0), (1, 2, 0), (1, 3, 0), (2, 4, 0), (2, 5, 0), (3, 3, 0), (3, 6, 0), (4, 0, 0),
      (4, 5, 0), (5, 5, 0), (5, 6, 0), (6, 0, 0), (6, 3, 0)], ["parity", "deterministic"])
game("parity-min-wins-everywhere", "parity", [("max", 1), ("min", 2), ("max", 3), ("min", 1)],
     [(0, 1, 0), (0, 2, 0), (1, 0, 0), (1, 3, 0), (2, 3, 0), (2, 0, 0), (3, 2, 0)], ["parity", "deterministic"])


# ---------------------------------------------------------------- tropical instances
TROP = []
NI = R.NEG_INF


def trop(name, A, B, tags, notes=""):
    TROP.append((name, A, B, tags, notes))


trop("2x2-feasible", [[0, 1], [2, 0]], [[1, 1], [3, 0]], ["feasible"])
trop("2x2-infeasible-coordinate", [[0, NI], [NI, 0]], [[NI, -1], [-1, NI]], ["infeasible"],
     "x0 <= x1 - 1 and x1 <= x0 - 1 force both coordinates to -inf")
trop("3x3-neg-inf-entries-feasible", [[0, NI, 1], [NI, 0, NI], [2, NI, NI]], [[NI, 2, NI], [1, NI, 0], [NI, 0, 3]],
     ["feasible", "-inf-entries"])
trop("row-with-empty-right-side", [[NI, 0, NI], [0, NI, NI]], [[NI, NI, NI], [NI, 1, 0]], ["infeasible", "empty-max"],
     "row 0 has right side -inf, forcing x1 = -inf; x0 then needs x1 or x2")
trop("homogenized-constant-feasible", [[0, 1, NI], [F(-1, 2), NI, 0], [NI, 0, 0]], [[NI, 0, 1], [0, 0, NI], [2, NI, NI]],
     ["feasible", "homogenized"], "coordinate 0 plays the constant term (Section 9 remark)")
trop("homogenized-constant-infeasible", [[0, NI], [NI, 0]], [[NI, -1], [0, NI]], ["infeasible", "homogenized"],
     "x0 <= x1 - 1 and x1 <= x0: no finite solution; constant coordinate 0 forced to -inf")
trop("3x3-rationals", [[F(1, 3), 0, NI], [NI, F(-2, 5), F(1, 7)], [0, NI, 0]],
     [[0, NI, F(1, 2)], [F(1, 4), 0, NI], [NI, F(3, 2), NI]], ["rationals"])
trop("unconstrained-column", [[0, NI], [0, NI]], [[NI, 0], [NI, -5]], ["feasible", "free-coordinate"],
     "column 1 never appears on a left side")
trop("4x3-mixed", [[0, 2, NI], [NI, 0, 1], [1, NI, 0], [0, 0, 0]], [[1, NI, 2], [0, 1, NI], [NI, 2, 0], [NI, NI, 1]],
     ["mixed"])
trop("entrywise-dominated", [[0, 1, 2], [3, 4, 5]], [[0, 1, 2], [3, 4, 6]], ["feasible", "trivial"])


# ---------------------------------------------------------------- build
def lp_vector(name, A, b, c, tags, notes):
    sol = R.lp_solve(A, b, c)
    exp = {"status": sol["status"], "rank_A": sol["rank"]}
    if sol["status"] == "optimal":
        exp.update(value=q(sol["value"]), x=[q(v) for v in sol["x"]], y=[q(v) for v in sol["y"]],
                   strictly_complementary=True, unique_x=sol["unique_x"], unique_y=sol["unique_y"],
                   tight_at_every_optimum=sol["tight_at_every_optimum"])
    elif sol["status"] == "infeasible":
        exp.update(y=[q(v) for v in sol["y"]], support=sol["support"])
    else:
        exp.update(x=[q(v) for v in sol["x"]], d=[q(v) for v in sol["d"]])
    return {"kind": "lp", "name": name, "tags": tags, "notes": notes, "n": len(c), "m": len(b),
            "A": [[q(v) for v in r] for r in A], "b": [q(v) for v in b], "c": [q(v) for v in c], "expect": exp}


def game_vector(g, tags, notes):
    work, v, opt_max, opt_min = R.game_solve(g)
    smax, smin = opt_max[0], opt_min[0]
    cert = R.game_certificate(work, g, v, smax, smin)
    for key in ("h_lower", "h_upper"):
        if key in cert:
            cert[key] = [q(x) for x in cert[key]]
    orig = {vx["id"]: vx["owner"] for vx in g["vertices"]}
    first = {e["from"]: e["to"] for e in reversed(g["edges"])}

    def strat(s, who):
        return {str(u): (s[u] if orig[u] == work.owner[u] and u in s else first[u])
                for u in sorted(orig) if orig[u] == who}

    exp = {"values": {str(i): q(x) for i, x in enumerate(v)},
           "strategy_max": strat(smax, "max"), "strategy_min": strat(smin, "min"),
           "certificate": cert,
           "optimal_positional_strategies": {"max": len(opt_max), "min": len(opt_min)}}
    out = dict(g)
    out.update(tags=tags, notes=notes, expect=exp)
    return out


def trop_vector(name, A, B, tags, notes):
    finite, x, certs, gv = R.tropical_solve(A, B)
    exp = {"status": "feasible" if all(finite) else "infeasible", "x": [q(v) for v in x],
           "certificates": certs, "agg_game_values": [q(v) for v in gv]}
    return {"kind": "tropical", "name": name, "tags": tags, "notes": notes, "m": len(A), "n": len(A[0]),
            "A": [[q(v) for v in r] for r in A], "B": [[q(v) for v in r] for r in B], "expect": exp}


def build():
    vecs = []
    for i, (name, A, b, c, tags, notes) in enumerate(LPS):
        vecs.append((f"lp-{i + 1:03d}-{name}.json", lp_vector(name, A, b, c, tags, notes)))
    for i, (g, tags, notes) in enumerate(GAMES):
        vecs.append((f"game-{i + 1:03d}-{g['name']}.json", game_vector(g, tags, notes)))
    for i, (name, A, B, tags, notes) in enumerate(TROP):
        vecs.append((f"trop-{i + 1:03d}-{name}.json", trop_vector(name, A, B, tags, notes)))
    return vecs


def main():
    verify = "--verify" in sys.argv
    vecs = build()
    bad = 0
    for fname, vec in vecs:
        path = os.path.join(OUT, fname)
        if verify:
            stored = json.load(open(path))
            if stored != vec:
                print(f"MISMATCH {fname}")
                bad += 1
        else:
            with open(path, "w") as f:
                json.dump(vec, f, indent=1)
                f.write("\n")
        errs = C.check(vec, vec["expect"])
        if errs:
            print(f"CHECK FAIL {fname}: {errs}")
            bad += 1
    if not verify:
        keep = {f for f, _ in vecs}
        for f in os.listdir(OUT):
            if f.endswith(".json") and f.split("-")[0] in ("lp", "game", "trop") and f not in keep:
                os.remove(os.path.join(OUT, f))
    kinds = {}
    for f, v in vecs:
        kinds[v["kind"]] = kinds.get(v["kind"], 0) + 1
    print(f"{len(vecs)} vectors {kinds}; failures: {bad}")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
