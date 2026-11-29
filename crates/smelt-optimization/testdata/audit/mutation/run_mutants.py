#!/usr/bin/env python3
"""Applies each mutant to the checkout, runs the crate's own suites and the audit checker tests, restores the file.
Run under one build slot:  SMELT_SEM_SLOTS=3 ~/scratch/smelt/sem python3 run_mutants.py [ids...]"""
import json, os, subprocess, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from mutants import MUTANTS
ROOT = "/home/lorenzo/.t3/worktrees/smelt/t3-e8824b60-4ef7ea555dcd5176"
SRC = ROOT + "/crates/smelt-optimization/src/"
OUT = os.path.expanduser("~/scratch/optaudit/mutation_results.jsonl")
CRATE = ["cargo", "test", "-p", "smelt-optimization", "--no-fail-fast"]
SUITES = {
    "crate": CRATE + ["--test", "vectors"],
    "audit": CRATE + ["--test", "audit", "--", "checker_", "diff_tropical", "diff_games", "diff_lp_reference", "robust_game"],
}
def run(cmd):
    r = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True)
    txt = r.stdout + r.stderr
    return r.returncode, txt
import signal
def _term(*_):
    raise KeyboardInterrupt
signal.signal(signal.SIGTERM, _term)
signal.signal(signal.SIGINT, _term)
subprocess.run(["git", "checkout", "--", "crates/smelt-optimization/src/certificates"], cwd=ROOT, check=True)
want = set(sys.argv[1:])
done = set()
if os.path.exists(OUT):
    done = {json.loads(l)["id"] for l in open(OUT)}
for id, f, old, new, note in MUTANTS:
    if (want and id not in want) or id in done:
        continue
    path = SRC + f
    orig = open(path).read()
    assert orig.count(old) == 1, id
    open(path, "w").write(orig.replace(old, new))
    res = {"id": id, "file": f, "note": note}
    t0 = time.time()
    try:
        for name, cmd in SUITES.items():
            code, txt = run(cmd)
            compile_err = "error: could not compile" in txt or "error[E" in txt
            res[name] = "compile-error" if compile_err else ("killed" if code != 0 else "survived")
            res[name + "_failed"] = sorted({l.split()[1] for l in txt.splitlines() if l.startswith("test ") and l.endswith("FAILED")})[:6]
    finally:
        open(path, "w").write(orig)
    res["secs"] = round(time.time() - t0)
    open(OUT, "a").write(json.dumps(res) + "\n")
    print(json.dumps(res), flush=True)
