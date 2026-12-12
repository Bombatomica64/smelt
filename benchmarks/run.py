#!/usr/bin/env python3
"""Interleave Node, standalone Bun and generated Rust, one process per case.

Keep the best batch median and every throughput observation for compatibility
with historical runs. A failed or inconsistent repeat invalidates the row.

Usage:
    python3 benchmarks/run.py [--repeats N] [--only LIB] [--case CASE] [--quick]
"""
from __future__ import annotations

import argparse
import json
import math
import os
import pathlib
import subprocess
import sys
import time

from prepare import BUN, BUN_BIN, NODE
from results_check import problems

ROOT = pathlib.Path(__file__).resolve().parent.parent
BENCH = ROOT / "benchmarks"
TS_DIR = BENCH / "ts"

RUST_BIN = {
    "remeda": ROOT / "target/compat-repos/remeda/dist-bench/target/release/remeda_bench",
    "es-toolkit": ROOT / "target/compat-repos/es-toolkit/dist-bench/target/release/es_toolkit_bench",
}


def run_json(cmd: list[str | pathlib.Path], env_extra: dict[str, str], cwd: pathlib.Path) -> dict:
    """Run one bench process and parse the single JSON object it prints."""

    env = dict(os.environ)
    env.update(env_extra)
    try:
        proc = subprocess.run(cmd, capture_output=True, text=True, env=env, cwd=cwd)
    except OSError as error:
        return {"error": str(error)}
    if proc.returncode != 0:
        return {"error": (proc.stderr or proc.stdout).strip()[:400]}
    line = proc.stdout.strip().splitlines()[-1] if proc.stdout.strip() else ""
    try:
        result = json.loads(line)
        if not isinstance(result, dict):
            return {"error": f"expected JSON object: {line[:200]}"}
        return result
    except json.JSONDecodeError:
        return {"error": f"unparseable output: {line[:200]}"}


def ts_cases(lib: str) -> list[str]:
    """List the case names the TypeScript runner exposes for lib."""
    out = subprocess.run([NODE, "run.mjs", "list", lib], check=True, capture_output=True, text=True, cwd=TS_DIR)
    return out.stdout.split()


def rust_cases(lib: str) -> list[str]:
    """List the case names the generated Rust bench binary for lib exposes."""
    out = subprocess.run([str(RUST_BIN[lib]), "list"], check=True, capture_output=True, text=True)
    return out.stdout.split()


def main() -> int:
    """Run the TypeScript and Rust benchmark cases selected by the command-line flags."""
    ap = argparse.ArgumentParser()
    ap.add_argument("--repeats", type=int, default=3)
    ap.add_argument("--only", choices=sorted(RUST_BIN))
    ap.add_argument("--case")
    ap.add_argument("--quick", action="store_true",
                    help="short warmup/measure budgets, for checking the plumbing")
    ap.add_argument("--out", default=str(BENCH / "results/results.json"))
    args = ap.parse_args()

    if args.repeats < 1:
        ap.error("--repeats must be positive")
    budget = {"SMELT_BENCH_WARMUP_MS": "150", "SMELT_BENCH_MEASURE_MS": "400",
              "SMELT_BENCH_MIN_SAMPLES": "5"} if args.quick else {}

    libs = [args.only] if args.only else list(RUST_BIN)
    results: dict = {"meta": {}, "baselines": {}, "rows": []}

    plan = []
    for lib in libs:
        js = ts_cases(lib)
        rust = rust_cases(lib)
        if not js or not set(js).issubset(rust):
            raise SystemExit(f"{lib}: empty JS suite or missing Rust cases: {set(js) - set(rust)}")
        results["baselines"][lib] = {
            "ts": run_json([NODE, "run.mjs", "baseline", lib], budget, TS_DIR),
            "bun": run_json([BUN_BIN / lib / js[0], "baseline"], budget, ROOT),
            "rust": run_json([RUST_BIN[lib], "baseline"], budget, ROOT),
        }
        for case in rust:
            if not args.case or case == args.case:
                plan.append({"lib": lib, "case": case, "has_ts": case in js})
    if not plan:
        ap.error("no matching cases")

    load_before = os.getloadavg()
    for repeat in range(args.repeats):
        for row in plan:
            lib, case = row["lib"], row["case"]
            print(f"[{repeat + 1}/{args.repeats}] {lib}/{case}", file=sys.stderr, flush=True)
            commands = []
            if row["has_ts"]:
                commands += [
                    ("ts", [NODE, "run.mjs", "run", lib, case], TS_DIR),
                    ("bun", [BUN_BIN / lib / case, "run"], ROOT),
                ]
            commands.append(("rust", [RUST_BIN[lib], "run", case], ROOT))
            first = repeat % len(commands)
            for side, cmd, cwd in commands[first:] + commands[:first]:
                keep_best(row, side, run_json(cmd, budget, cwd))

    results["rows"] = plan
    results["meta"] = {
        "repeats": args.repeats,
        "quick": args.quick,
        "node": subprocess.check_output([NODE, "--version"], text=True).strip(),
        "bun": subprocess.check_output([BUN, "--version"], text=True).strip(),
        "rustc": subprocess.run(["rustc", "--version"], capture_output=True, text=True).stdout.strip(),
        "commit": git_commit(),
        # Contention makes runs slower and noisier; the load says how comparable two runs are.
        "loadavg_before": [round(x, 2) for x in load_before],
        "loadavg_after": [round(x, 2) for x in os.getloadavg()],
        "generated_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
    }

    out = pathlib.Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(results, indent=2))
    print(f">> wrote {out}", file=sys.stderr)
    failures = problems(results)
    for problem in failures:
        print(f"!! {problem}", file=sys.stderr)
    return int(bool(failures))


def git_commit() -> str:
    """The checkout's HEAD, marked `-dirty` when tracked files differ from it."""
    def git(*a: str) -> str:
        return subprocess.run(["git", *a], capture_output=True, text=True, cwd=ROOT).stdout.strip()
    return git("rev-parse", "--short=9", "HEAD") + ("-dirty" if git("status", "--porcelain", "-uno") else "")


def keep_best(entry: dict, side: str, result: dict | None) -> None:
    """Keep the fastest observation of a side across repeats.

    Preserve historical best-of-repeat reporting. Retain all throughputs
    and CPU costs so callers can also compute medians and inspect spread.
    """
    if not result or "error" in result:
        entry.setdefault(f"{side}_error", (result or {}).get("error", "no result"))
        return
    prev = entry.get(side)
    metrics = ("iterations", "samples", "ops_per_sec", "ns_per_op_median")
    if (result.get("kind") != "result" or result.get("case") != entry["case"]
            or not isinstance(result.get("checksum"), int)
            or not all(isinstance(v, (int, float)) and math.isfinite(v) and v > 0
                       for v in map(result.get, metrics))):
        entry.setdefault(f"{side}_error", f"invalid result: {str(result)[:200]}")
        return
    if prev and prev["checksum"] != result["checksum"]:
        entry.setdefault(f"{side}_error", "checksum changed between repeats")
        return
    entry.setdefault(f"{side}_observations", []).append(result["ops_per_sec"])
    entry.setdefault(f"{side}_cpu_ns_observations", []).append(result.get("cpu_ns_per_op"))
    if prev is None or result["ns_per_op_median"] < prev["ns_per_op_median"]:
        entry[side] = result


if __name__ == "__main__":
    raise SystemExit(main())
