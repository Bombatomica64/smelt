#!/usr/bin/env python3
"""Print the TS vs Rust table of a run next to the committed baseline.

Each paired case shows the time per op on both sides, the Rust/TS ratio now, the
same ratio in the baseline, and how it moved. Ratios, not raw times, are compared
across runs: the two sides of one run share the machine's load, two runs do not.

Exits non-zero when the run cannot be compared honestly: a case whose TS and Rust
checksums disagree, a checksum that differs from the baseline's (the inputs are
fixed, so the answer must be too), or a baseline case that is missing or failed.
Speed is never a failure: a shared machine is too noisy for a hard threshold.

Usage:
    python3 benchmarks/compare.py [--new results/latest.json] [--base results/results.json]
"""
from __future__ import annotations

import argparse
import json
import math
import pathlib

BENCH = pathlib.Path(__file__).resolve().parent


def per_op(ops_per_sec: float) -> str:
    """Time per op with a unit that keeps three significant digits."""
    seconds = 1 / ops_per_sec
    for unit, scale in (("s", 1), ("ms", 1e-3), ("µs", 1e-6)):
        if seconds >= scale:
            return f"{seconds / scale:.3g} {unit}"
    return f"{seconds / 1e-9:.3g} ns"


def slower(ratio: float) -> str:
    """A Rust/TS throughput ratio as `N× slower` or `N× faster`."""
    return f"{1 / ratio:.3g}× slower" if ratio < 1 else f"{ratio:.3g}× faster"


def change(now: float, base: float) -> str:
    """How the Rust/TS ratio moved; a loss is always printed as a loss."""
    gain = now / base
    if gain >= 1:
        return f"{gain:.2f}× better"
    return f"**{1 / gain:.2f}× worse**"


def paired(data: dict) -> dict[tuple[str, str], dict]:
    """The rows with both sides measured, keyed by (library, case)."""
    return {(r["lib"], r["case"]): r for r in data["rows"] if r.get("ts") and r.get("rust")}


def ratio(row: dict) -> float:
    """Rust throughput over TS throughput."""
    return row["rust"]["ops_per_sec"] / row["ts"]["ops_per_sec"]


def main() -> int:
    """Print the comparison table; return 1 when a checksum or a case is off."""
    ap = argparse.ArgumentParser()
    ap.add_argument("--new", default=str(BENCH / "results/latest.json"))
    ap.add_argument("--base", default=str(BENCH / "results/results.json"))
    args = ap.parse_args()

    new = json.loads(pathlib.Path(args.new).read_text())
    base = json.loads(pathlib.Path(args.base).read_text())
    now_rows, base_rows = paired(new), paired(base)
    problems: list[str] = []

    print(f"run:      {new['meta'].get('commit', '?')} {new['meta']['generated_at']} "
          f"({new['meta']['repeats']} repeats, node {new['meta']['node']}, "
          f"load {new['meta'].get('loadavg_before', '?')})")
    print(f"baseline: {base['meta'].get('commit', '?')} {base['meta']['generated_at']} "
          f"({base['meta']['repeats']} repeats, node {base['meta']['node']}, "
          f"load {base['meta'].get('loadavg_before', '?')})")
    print()
    print("| Case | TS | Rust | Rust vs TS | Baseline | Change |")
    print("|---|--:|--:|--:|--:|--:|")
    gains = []
    for key, row in now_rows.items():
        lib, case = key
        ts, rs = row["ts"], row["rust"]
        if ts["checksum"] != rs["checksum"]:
            problems.append(f"{lib}/{case}: TS checksum {ts['checksum']} != Rust {rs['checksum']}")
        then = base_rows.get(key)
        if then is None:
            print(f"| {lib} `{case}` | {per_op(ts['ops_per_sec'])} | {per_op(rs['ops_per_sec'])} "
                  f"| {slower(ratio(row))} | — | new case |")
            continue
        if then["rust"]["checksum"] != rs["checksum"]:
            problems.append(f"{lib}/{case}: checksum {rs['checksum']} != baseline "
                            f"{then['rust']['checksum']}")
        gains.append(ratio(row) / ratio(then))
        print(f"| {lib} `{case}` | {per_op(ts['ops_per_sec'])} | {per_op(rs['ops_per_sec'])} "
              f"| {slower(ratio(row))} | {slower(ratio(then))} | {change(ratio(row), ratio(then))} |")
    for key in base_rows.keys() - now_rows.keys():
        problems.append(f"{key[0]}/{key[1]}: in the baseline, missing or failed in this run")
    for row in new["rows"]:
        for side in ("ts", "rust"):
            if row.get(f"{side}_error"):
                problems.append(f"{row['lib']}/{row['case']} ({side}): {row[f'{side}_error']}")

    if now_rows:
        ratios = [ratio(r) for r in now_rows.values()]
        geo = math.exp(sum(map(math.log, ratios)) / len(ratios))
        print()
        print(f"{len(ratios)} paired cases; geometric mean: Rust {slower(geo)}.")
    if gains:
        geo_gain = math.exp(sum(map(math.log, gains)) / len(gains))
        print(f"Against the baseline: {sum(g > 1 for g in gains)} better, "
              f"{sum(g < 1 for g in gains)} worse; geometric mean {change(geo_gain, 1)}.")
    for problem in problems:
        print(f"!! {problem}")
    return 1 if problems else 0


if __name__ == "__main__":
    raise SystemExit(main())
