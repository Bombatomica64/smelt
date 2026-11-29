#!/usr/bin/env python3
"""Planted-defect test for check_certificates.py: every vector's own certificate must pass with
the "expect" block removed from the instance (so only the certificate logic is exercised), and
every mutation below must be rejected. Run: python3 -I test_checker.py"""
import copy
import glob
import json
import os
import sys
from fractions import Fraction as F

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import check_certificates as C  # noqa: E402

VEC = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "vectors")
q = lambda x: str(x.numerator) if x.denominator == 1 else f"{x.numerator}/{x.denominator}"


def mutations(v):
    """Each mutation provably invalidates the certificate (or the value, checked against expect)."""
    e = v["expect"]
    if v["kind"] == "lp":
        A = [[F(t) for t in r] for r in v["A"]]
        row = next((r for r in A if any(t != 0 for t in r)), None)
        out = lambda x: [q(F(t) + 10 ** 40 * a) for t, a in zip(x, row)]  # leaves {A_i x <= b_i}
        if e["status"] == "optimal":
            m = copy.deepcopy(e); m["value"] = q(F(m["value"]) + 1); yield "value+1", m
            m = copy.deepcopy(e); m["y"][0] = q(F(m["y"][0]) + 1); yield "y0+1", m
            if row:
                m = copy.deepcopy(e); m["x"] = out(m["x"]); yield "x pushed outside", m
        elif e["status"] == "infeasible":
            m = copy.deepcopy(e); m["y"] = [q(-F(t)) for t in m["y"]]; yield "y negated", m
            ks = [k for k, t in enumerate(e["y"]) if F(t) != 0 and any(a != 0 for a in A[k])]
            if len(ks) >= 2:
                m = copy.deepcopy(e); m["y"][ks[0]] = q(F(m["y"][ks[0]]) * 2); yield "y entry doubled", m
        else:
            m = copy.deepcopy(e); m["d"] = [q(-F(t)) for t in m["d"]]; yield "d negated", m
            if row:
                m = copy.deepcopy(e); m["x"] = out(m["x"]); yield "x pushed outside", m
    elif v["kind"] == "game":
        m = copy.deepcopy(e); k = next(iter(m["values"])); m["values"][k] = q(F(m["values"][k]) + F(1, 1000))
        yield "value+1/1000", m
        cert = e["certificate"]
        if cert["kind"] == "gain_bias" and v["objective"] in ("meanpayoff",):
            own = {x["id"]: x["owner"] for x in v["vertices"]}
            succ = {}
            for ed in v["edges"]:
                succ.setdefault(ed["from"], []).append(ed["to"])
            for key, who, strat, sgn in (("h_lower", "max", e["strategy_max"], 1), ("h_upper", "min", e["strategy_min"], -1)):
                # a vertex all of whose actions in this one-player MDP leave it
                for u in sorted(own):
                    acts = [strat[str(u)]] if own[u] == who else succ[u]
                    if all(t != u for t in acts):
                        m = copy.deepcopy(e)
                        m["certificate"][key][u] = q(F(m["certificate"][key][u]) + sgn * 10 ** 6)
                        yield f"{key}[{u}] shifted", m
                        break
    else:
        A = [[None if t == "-inf" else F(t) for t in r] for r in v["A"]]
        B = [[None if t == "-inf" else F(t) for t in r] for r in v["B"]]
        if e["status"] == "feasible":
            pair = next(((r, j) for r in range(len(A)) for j in range(len(A[0]))
                         if A[r][j] is not None and B[r][j] is None), None)
            if pair:
                m = copy.deepcopy(e); j = pair[1]; m["x"][j] = q(F(m["x"][j]) + 10 ** 6)
                yield f"x{j} raised", m
        else:
            m = copy.deepcopy(e); i = next(iter(m["certificates"])); m["certificates"][i] = {}
            yield "certificate removed", m
            m = copy.deepcopy(e); i = m["x"].index("-inf"); m["x"][i] = "0"
            yield "forced coordinate made finite", m


def main():
    passed = rejected = missed = 0
    for f in sorted(glob.glob(os.path.join(VEC, "*.json"))):
        v = json.load(open(f))
        bare = {k: x for k, x in v.items() if k != "expect"}
        errs = C.check(bare, v["expect"])
        if errs:
            print(f"OWN CERT FAILS {os.path.basename(f)}: {errs}")
            missed += 1
            continue
        passed += 1
        for label, m in mutations(v):
            target = v if label.startswith("value") else bare  # value mutations need the expect block
            if C.check(target, m):
                rejected += 1
            else:
                print(f"MUTATION NOT DETECTED {os.path.basename(f)}: {label}")
                missed += 1
    print(f"own certificates pass: {passed}; mutations rejected: {rejected}; problems: {missed}")
    sys.exit(1 if missed else 0)


if __name__ == "__main__":
    main()
