#!/usr/bin/env python3
"""Standalone certificate checkers (CONVENTIONS.md). Shares NO code with refsolve.py.
Only exact rational arithmetic and local inequality checks; each checker is < 100 lines.

usage: check_certificates.py VECTOR.json [OUTCOME.json]
  With one argument the vector's own "expect" block is checked as the outcome.
  Exit status 0 iff every check passes. Importable: check(instance, outcome) -> list of errors.
"""
import json
import sys
from fractions import Fraction as F


def Q(s):
    return None if s == "-inf" else F(s)


def dot(u, v):
    return sum((a * b for a, b in zip(u, v)), F(0))


# ------------------------------------------------------------------ LP (Theorem 1 certificates)
def rank(rows, n):
    M, r = [list(x) for x in rows], 0
    for c in range(n):
        p = next((i for i in range(r, len(M)) if M[i][c] != 0), None)
        if p is None:
            continue
        M[r], M[p] = M[p], M[r]
        for i in range(r + 1, len(M)):
            f = M[i][c] / M[r][c]
            M[i] = [a - f * b for a, b in zip(M[i], M[r])]
        r += 1
    return r


def check_lp(inst, out):
    err = []
    A = [[F(v) for v in row] for row in inst["A"]]
    b, c = [F(v) for v in inst["b"]], [F(v) for v in inst["c"]]
    m, n = len(A), len(c)
    if inst["m"] != m or inst["n"] != n or any(len(r) != n for r in A) or len(b) != m:
        return ["shape mismatch"]
    st = out["status"]
    AT = lambda y: [sum((A[i][j] * y[i] for i in range(m)), F(0)) for j in range(n)]
    if st == "optimal":
        x, y, val = [F(v) for v in out["x"]], [F(v) for v in out["y"]], F(out["value"])
        s = [b[i] - dot(A[i], x) for i in range(m)]
        if any(v < 0 for v in s): err.append("primal infeasible")
        if any(v < 0 for v in y): err.append("y has a negative entry")
        if AT(y) != c: err.append("A^T y != c")
        if not (dot(b, y) == dot(c, x) == val): err.append("b^T y, c^T x, value differ")
        if out.get("strictly_complementary") and any(si + yi <= 0 for si, yi in zip(s, y)):
            err.append("not strictly complementary (s + y > 0 fails)")
    elif st == "infeasible":
        y = [F(v) for v in out["y"]]
        if any(v < 0 for v in y): err.append("y has a negative entry")
        if any(v != 0 for v in AT(y)): err.append("A^T y != 0")
        if not dot(b, y) < 0: err.append("b^T y >= 0")
        if sum(1 for v in y if v != 0) > rank(A, n) + 1: err.append("|supp y| > rank A + 1")
    elif st == "unbounded":
        x, d = [F(v) for v in out["x"]], [F(v) for v in out["d"]]
        if any(dot(A[i], x) > b[i] for i in range(m)): err.append("base point infeasible")
        if any(dot(A[i], d) > 0 for i in range(m)): err.append("A d <= 0 fails")
        if not dot(c, d) > 0: err.append("c^T d <= 0")
    else:
        err.append(f"unknown status {st}")
    exp = inst.get("expect", {})
    if exp and exp["status"] != st: err.append(f"status {st} != expected {exp['status']}")
    if exp.get("status") == "optimal" and st == "optimal" and F(exp["value"]) != F(out["value"]):
        err.append("optimal value differs from expected")
    return err


# ------------------------------------------------------------------ games
def arena(inst):
    owner = {v["id"]: v["owner"] for v in inst["vertices"]}
    prio = {v["id"]: v.get("priority", 0) for v in inst["vertices"]}
    E = {u: [] for u in owner}
    for e in inst["edges"]:
        E[e["from"]].append((e["to"], F(e.get("weight", "0")), F(e["prob"]) if "prob" in e else None))
    obj, T = inst["objective"], set(inst.get("target", []))
    if obj in ("reachability", "stochastic_reach", "safety"):  # mean-payoff encoding (paper Sec. 8)
        safety = obj == "safety"
        for u in owner:
            if (u not in T) if safety else (u in T):
                E[u], owner[u] = [(u, F(0) if safety else F(1), None)], "max"
            else:
                E[u] = [(v, F(1) if safety else F(0), p) for v, _, p in E[u]]
    return owner, prio, E


def acts(owner, E, u, strat):
    """Actions (P as list of (succ, prob), reward) at u; a fixed strategy keeps only its edge."""
    if owner[u] == "random":
        return [([(v, p) for v, _, p in E[u]], sum((p * w for _, w, p in E[u]), F(0)))]
    es = [(v, w) for v, w, _ in E[u] if strat is None or owner[u] not in strat or v == strat[owner[u]][u]]
    return [([(v, F(1))], w) for v, w in es]


def check_game(inst, out):
    err = []
    owner, prio, E = arena(inst)
    v = {int(k): F(x) for k, x in out["values"].items()}
    sig = {u: out["strategy_max"].get(str(u)) for u in owner if owner[u] == "max"}
    tau = {u: out["strategy_min"].get(str(u)) for u in owner if owner[u] == "min"}
    for u, s in list(sig.items()) + list(tau.items()):
        if len(E[u]) > 1 and s not in [x for x, _, _ in E[u]]: err.append(f"bad strategy at {u}")
        if len(E[u]) == 1: (sig if owner[u] == "max" else tau)[u] = E[u][0][0]
    if err: return err
    cert, obj = out["certificate"], inst["objective"]
    PV = lambda P, h: sum((p * h[j] for j, p in P), F(0))
    if cert["kind"] == "bellman":  # unique fixed point of the contraction (8.1) + attaining choices
        lam = F(inst["lambda"])
        if not 0 < lam < 1: return [f"lambda {lam} is not in (0,1)"]
        for u in owner:
            q = {x: w + lam * v[x] for x, w, _ in E[u]}
            if owner[u] == "random":
                ok = v[u] == sum((p * q[x] for x, _, p in E[u]), F(0))
            else:
                ext = max(q.values()) if owner[u] == "max" else min(q.values())
                ok = v[u] == ext == q[(sig if owner[u] == "max" else tau)[u]]
            if not ok: err.append(f"Bellman equation fails at {u}")
    elif cert["kind"] == "gain_bias":  # one-player multichain optimality inequalities
        for name, h, fixed, sgn in (("lower", cert["h_lower"], {"max": sig}, 1),
                                    ("upper", cert["h_upper"], {"min": tau}, -1)):
            h = [F(x) for x in h]
            for u in owner:
                for P, r in acts(owner, E, u, fixed):
                    if sgn * (PV(P, v) - v[u]) < 0: err.append(f"{name}: gain inequality at {u}")
                    if sgn * (r + PV(P, h) - v[u] - h[u]) < 0: err.append(f"{name}: bias inequality at {u}")
    elif cert["kind"] == "parity_regions":  # deterministic arenas only
        if any(o == "random" for o in owner.values()): return ["parity_regions needs a deterministic arena"]
        if any(x not in (0, 1) for x in v.values()): return ["parity values must be 0/1"]
        for win, fixed, bad in ((1, {"max": sig}, 1), (0, {"min": tau}, 0)):
            succ = {u: [P[0][0] for P, _ in acts(owner, E, u, fixed)] for u in owner}
            for s in [u for u in owner if v[u] == win]:
                R, st = {s}, [s]
                while st:
                    for y in succ[st.pop()]:
                        if y not in R: R.add(y); st.append(y)
                if any(v[y] != win for y in R): err.append(f"region {win} not closed from {s}")
                for u in R:  # an odd (bad=1) / even (bad=0) max-priority cycle through u?
                    if prio[u] % 2 != bad: continue
                    ok = {y for y in R if prio[y] <= prio[u]}
                    seen, st = set(), [y for y in succ[u] if y in ok]
                    while st:
                        y = st.pop()
                        if y == u: err.append(f"losing cycle through {u} in region {win}"); break
                        if y not in seen: seen.add(y); st.extend(z for z in succ[y] if z in ok)
    else:
        err.append("unknown certificate kind")
    exp = inst.get("expect", {})
    if exp and {int(k): F(x) for k, x in exp["values"].items()} != v: err.append("values differ from expected")
    return err


# ------------------------------------------------------------------ tropical (Corollary 12)
def check_tropical(inst, out):
    err = []
    A = [[Q(s) for s in row] for row in inst["A"]]
    B = [[Q(s) for s in row] for row in inst["B"]]
    m, n = len(A), len(A[0])
    x = [Q(s) for s in out["x"]]
    tmax = lambda M, r: max((M[r][j] + x[j] for j in range(n) if M[r][j] is not None and x[j] is not None), default=None)
    for r in range(m):
        lhs, rhs = tmax(A, r), tmax(B, r)
        if lhs is not None and (rhs is None or lhs > rhs): err.append(f"row {r} violated")
    for i in range(n):
        if x[i] is not None: continue
        tau = {int(k): v for k, v in out.get("certificates", {}).get(str(i), {}).items()}
        R, st, W = {("c", i)}, [("c", i)], {}  # reachable part of the graph with Min fixed to tau
        while st:
            u = st.pop()
            if u[0] == "c":
                r = tau.get(u[1])
                if r is None or A[r][u[1]] is None: err.append(f"cert {i}: no finite row at {u[1]}"); break
                nxt = [(("r", r), -A[r][u[1]])]
            else:
                nxt = [(("c", j), B[u[1]][j]) for j in range(n) if B[u[1]][j] is not None]
                if not nxt: continue  # row with empty right side: forces its finite-a columns to -inf
            for y, w in nxt:
                W[u, y] = w
                if y not in R: R.add(y); st.append(y)
        V = sorted(R)
        D = {(p, q): W.get((p, q)) for p in V for q in V}  # max-plus Floyd-Warshall
        for k in V:
            for p in V:
                for q in V:
                    if D[p, k] is not None and D[k, q] is not None and (D[p, q] is None or D[p, k] + D[k, q] > D[p, q]):
                        D[p, q] = D[p, k] + D[k, q]
        if any(D[p, p] is not None and D[p, p] >= 0 for p in V): err.append(f"cert {i}: nonnegative cycle")
    exp = inst.get("expect", {})
    st = "feasible" if all(v is not None for v in x) else "infeasible"
    if out.get("status", st) != st: err.append("status inconsistent with x")
    if exp and [s == "-inf" for s in exp["x"]] != [v is None for v in x]: err.append("finite support differs")
    return err


def check(inst, out):
    return {"lp": check_lp, "game": check_game, "tropical": check_tropical}[inst["kind"]](inst, out)


if __name__ == "__main__":
    inst = json.load(open(sys.argv[1]))
    out = json.load(open(sys.argv[2])) if len(sys.argv) > 2 else inst["expect"]
    errors = check(inst, out)
    print("OK" if not errors else "FAIL: " + "; ".join(errors))
    sys.exit(1 if errors else 0)
