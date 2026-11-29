#!/usr/bin/env python3
"""Regenerates testdata/audit/games.json and trop.json with answers from the independent reference solver
(refsolve.py: exhaustive positional strategy enumeration with exact chains; AGG game for tropical).
    python3 -I gen_audit_games.py /path/to/splp/spec/tools OUT_DIR"""
import json
import random
import sys
from fractions import Fraction as F

sys.path.insert(0, sys.argv[1])
import refsolve  # noqa: E402

rng = random.Random(0xC0FFEE)
q = refsolve.q2s


def distribution(k):
    cuts = sorted(rng.sample(range(1, 12), k - 1)) if k > 1 else []
    parts = [b - a for a, b in zip([0] + cuts, cuts + [12])]
    return [F(p, 12) for p in parts]


def arena(n, objective, stochastic):
    owners = [rng.choice(["max", "min", "random"] if stochastic else ["max", "min"]) for _ in range(n)]
    verts = [{"id": i, "owner": o} for i, o in enumerate(owners)]
    edges = []
    for u in range(n):
        k = rng.randint(1, min(3, n))
        succ = rng.sample(range(n), k)
        probs = distribution(k) if owners[u] == "random" else [None] * k
        for v, p in zip(succ, probs):
            e = {"from": u, "to": v, "weight": str(rng.randint(-3, 4))}
            if p is not None:
                e["prob"] = q(p)
            edges.append(e)
    g = {"kind": "game", "objective": objective, "vertices": verts, "edges": edges}
    if objective == "discounted":
        g["lambda"] = rng.choice(["1/2", "9/10", "99/100", "1/3"])
    if objective == "parity":
        for vx in verts:
            vx["priority"] = rng.randint(0, 4)
    if objective in ("reachability", "stochastic_reach", "safety"):
        g["target"] = sorted(rng.sample(range(n), rng.randint(1, max(1, n // 2))))
    return g


games = []
plan = [("discounted", True, 14), ("meanpayoff", False, 12), ("meanpayoff", True, 10), ("parity", False, 12),
        ("reachability", False, 6), ("stochastic_reach", True, 10), ("safety", False, 4), ("safety", True, 4)]
for objective, stochastic, count in plan:
    done = 0
    while done < count:
        g = arena(rng.randint(2, 5), objective, stochastic)
        try:
            _, v, _, _ = refsolve.game_solve(g)
        except (AssertionError, KeyError):
            continue
        g["expect"] = {"values": {str(i): q(x) for i, x in enumerate(v[: len(g["vertices"])])}}
        games.append(g)
        done += 1

trop = []
while len(trop) < 40:
    m, n = rng.randint(1, 3), rng.randint(1, 3)
    ent = lambda: None if rng.random() < 0.25 else F(rng.randint(-3, 3))
    A = [[ent() for _ in range(n)] for _ in range(m)]
    B = [[ent() for _ in range(n)] for _ in range(m)]
    try:
        finite, x, certs, _ = refsolve.tropical_solve(A, B)
    except (AssertionError, KeyError):
        continue
    enc = lambda M: [[q(v) for v in r] for r in M]
    trop.append({"kind": "tropical", "m": m, "n": n, "A": enc(A), "B": enc(B), "expect": {"finite": [bool(f) for f in finite]}})

out = sys.argv[2]
json.dump(games, open(out + "/games.json", "w"), indent=0)
json.dump(trop, open(out + "/trop.json", "w"), indent=0)
print(len(games), len(trop), file=sys.stderr)
