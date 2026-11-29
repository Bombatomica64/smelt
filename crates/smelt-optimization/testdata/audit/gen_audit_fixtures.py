#!/usr/bin/env python3
"""Regenerates testdata/audit/lp.json: random LPs with the answer of the independent exact reference
solver (refsolve.py, outside this repo). Usage:
    python3 -I gen_audit_fixtures.py /path/to/splp/spec/tools > lp.json
Categories: random, degenerate, rank_deficient, redundant, infeasible, unbounded, scaled (2^+-200 row and
column scalings), bits (fixed 2x4 shape, growing bit length)."""
import json
import random
import sys
from fractions import Fraction as F

sys.path.insert(0, sys.argv[1])
import refsolve  # noqa: E402

rng = random.Random(0x5EED)


def q(v):
    v = F(v)
    return str(v.numerator) if v.denominator == 1 else f"{v.numerator}/{v.denominator}"


def ri(lo, hi):
    return rng.randint(lo, hi)


def rowvec(n, lo=-4, hi=4):
    return [ri(lo, hi) for _ in range(n)]


def make(cat, A, b, c):
    A = [[F(v) for v in r] for r in A]
    b = [F(v) for v in b]
    c = [F(v) for v in c]
    m, n = len(A), len(A[0])
    res = refsolve.lp_solve(A, b, c)
    expect = {"status": res["status"]}
    if res["status"] == "optimal":
        expect["value"] = q(res["value"])
    return {"cat": cat, "n": n, "m": m, "A": [[q(v) for v in r] for r in A], "b": [q(v) for v in b],
            "c": [q(v) for v in c], "expect": expect}


def random_lp():
    n, m = ri(1, 3), ri(2, 6)
    A = [rowvec(n) for _ in range(m)]
    return A, rowvec(m, -3, 8), rowvec(n)


def degenerate():
    n, m = ri(2, 3), ri(4, 6)
    x0 = rowvec(n, -2, 2)
    A = [rowvec(n) for _ in range(m)]
    b = []
    for i, r in enumerate(A):  # many rows tight at x0
        at = sum(a * x for a, x in zip(r, x0))
        b.append(at + (0 if i < m - 1 or rng.random() < 0.5 else ri(0, 3)))
    return A, b, rowvec(n)


def rank_deficient():
    n, m = 3, ri(3, 6)
    basis = [rowvec(n), rowvec(n)]
    A = []
    for _ in range(m):
        s, t = ri(-2, 2), ri(-2, 2)
        A.append([s * u + t * v for u, v in zip(*basis)])
    c = [ri(-2, 2) * u + ri(-2, 2) * v for u, v in zip(*basis)] if rng.random() < 0.6 else rowvec(n)
    return A, rowvec(m, -2, 6), c


def redundant():
    n = ri(1, 3)
    base = [rowvec(n) for _ in range(ri(2, 3))]
    b0 = [ri(0, 6) for _ in base]
    A, b = [], []
    for _ in range(ri(2, 3)):  # duplicates and positive multiples (some looser)
        for r, v in zip(base, b0):
            k = ri(1, 3)
            A.append([k * a for a in r])
            b.append(k * v + ri(0, 2))
    return A, b, rowvec(n)


def infeasible():
    n = ri(1, 3)
    A, b, c = random_lp()
    A = [r[:n] + [0] * max(0, n - len(r)) for r in A][: 4]
    A = [rowvec(n) for _ in range(len(A))]
    d = rowvec(n)
    A.append(d)
    A.append([-v for v in d])
    b = rowvec(len(A) - 2, -3, 8) + [-ri(1, 3), -ri(0, 2)]
    return A, b, rowvec(n)


def unbounded():
    n = ri(2, 3)
    d = rowvec(n, -2, 2)
    if not any(d):
        d[0] = 1
    A = []
    for _ in range(ri(2, 5)):  # rows orthogonal-or-negative along d keep d a recession direction
        r = rowvec(n)
        dot = sum(a * x for a, x in zip(r, d))
        if dot > 0:
            r = [-a for a in r]
        A.append(r)
    b = rowvec(len(A), 0, 6)
    c = [ri(1, 2) * x for x in d]
    return A, b, c


def scaled(base):
    A, b, c = base
    n, m = len(A[0]), len(A)
    rs = [ri(-200, 200) for _ in range(m)]
    cs = [ri(-200, 200) for _ in range(n)]
    A2 = [[F(A[i][j]) * F(2) ** (rs[i] + cs[j]) for j in range(n)] for i in range(m)]
    b2 = [F(b[i]) * F(2) ** rs[i] for i in range(m)]
    c2 = [F(c[j]) * F(2) ** cs[j] for j in range(n)]
    return A2, b2, c2


def bits_lp(k):
    top = 2 ** k
    A = [[ri(-top, top) for _ in range(2)] for _ in range(4)]
    b = [ri(-top, top * 3) for _ in range(4)]
    if rng.random() < 0.7:  # box so that most are optimal
        A += [[1, 0], [-1, 0], [0, 1], [0, -1]]
        b += [ri(1, top * 2) for _ in range(4)]
    return A, b, [ri(-top, top), ri(-top, top)]


def boxed(gen):
    """With probability 0.7 add |x_j| <= bound rows so that the LP is bounded (feasibility is untouched)."""
    def g():
        A, b, c = gen()
        if rng.random() < 0.7:
            n = len(A[0])
            for j in range(n):
                e = [0] * n
                e[j] = 1
                A.append(e)
                b.append(ri(1, 6))
                A.append([-v for v in e])
                b.append(ri(1, 6))
        return A, b, c
    return g


out = []
for cat, gen, count in (("random", boxed(random_lp), 40), ("degenerate", boxed(degenerate), 30),
                        ("rank_deficient", boxed(rank_deficient), 25), ("redundant", boxed(redundant), 20),
                        ("infeasible", infeasible, 20), ("unbounded", unbounded, 20)):
    for _ in range(count):
        out.append(make(cat, *gen()))
for gen in (boxed(random_lp), boxed(degenerate), unbounded, infeasible, boxed(rank_deficient)):
    for _ in range(8):
        out.append(make("scaled_2pm200", *scaled(gen())))
for k in (1, 8, 16, 32, 64, 128, 256):
    for _ in range(4):
        out.append(make(f"bits_{k}", *bits_lp(k)))
json.dump(out, sys.stdout, indent=0)
