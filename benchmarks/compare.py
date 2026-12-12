#!/usr/bin/env python3
"""Compare generated Rust with Node and standalone Bun.

Show the change relative to Node so historical two-runner baselines still work.
Exit nonzero on missing cases, process failures or checksum disagreements.
Speed never fails a run.

Usage:
    python3 benchmarks/compare.py [--new results/latest.json] [--base results/results.json]
"""
from __future__ import annotations

import argparse
import json
import math
import pathlib
import statistics

from results_check import problems, row_errors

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
    return {(r["lib"], r["case"]): r for r in data["rows"]
            if r.get("ts") and not row_errors(r, "bun" in data["meta"])}


def ratio(row: dict, side: str = "ts") -> float:
    """Rust throughput relative to the selected JavaScript engine."""
    return row["rust"]["ops_per_sec"] / row[side]["ops_per_sec"]


def main() -> int:
    """Print the comparison table; return 1 when a checksum or a case is off."""
    ap = argparse.ArgumentParser()
    ap.add_argument("--new", default=str(BENCH / "results/latest.json"))
    ap.add_argument("--base", default=str(BENCH / "results/results.json"))
    args = ap.parse_args()

    new = json.loads(pathlib.Path(args.new).read_text())
    base = json.loads(pathlib.Path(args.base).read_text())
    now_rows, base_rows = paired(new), paired(base)
    errors = problems(new) + [f"baseline {error}" for error in problems(base)]
    with_bun = "bun" in new["meta"]
    if "bun" in base["meta"] and not with_bun:
        errors.append("Bun is missing from this run")
    if not now_rows:
        errors.append("no valid paired cases")

    print(f"run:      {new['meta'].get('commit', '?')} {new['meta']['generated_at']} "
          f"({new['meta']['repeats']} repeats, node {new['meta']['node']}, bun {new['meta'].get('bun', '—')}, "
          f"load {new['meta'].get('loadavg_before', '?')})")
    print(f"baseline: {base['meta'].get('commit', '?')} {base['meta']['generated_at']} "
          f"({base['meta']['repeats']} repeats, node {base['meta']['node']}, "
          f"load {base['meta'].get('loadavg_before', '?')})")
    print()
    print("| Case | Node | Bun AOT | Rust | Rust vs Bun | Rust vs Node | Previous vs Node | Change vs Node |")
    print("|---|--:|--:|--:|--:|--:|--:|--:|")
    gains = []
    for key, row in now_rows.items():
        lib, case = key
        ts, rs = row["ts"], row["rust"]
        then = base_rows.get(key)
        if then and then["rust"]["checksum"] != rs["checksum"]:
            errors.append(f"{lib}/{case}: checksum {rs['checksum']} != baseline "
                          f"{then['rust']['checksum']}")
            continue
        previous = "— | new case"
        if then:
            gains.append(ratio(row) / ratio(then))
            previous = f"{slower(ratio(then))} | {change(ratio(row), ratio(then))}"
        bun_time = per_op(row["bun"]["ops_per_sec"]) if with_bun else "—"
        bun_ratio = slower(ratio(row, "bun")) if with_bun else "—"
        print(f"| {lib} `{case}` | {per_op(ts['ops_per_sec'])} | {bun_time} | "
              f"{per_op(rs['ops_per_sec'])} | {bun_ratio} | {slower(ratio(row))} | {previous} |")
    for key in base_rows.keys() - now_rows.keys():
        errors.append(f"{key[0]}/{key[1]}: in the baseline, missing or failed in this run")
    if errors:
        for error in errors:
            print(f"!! {error}")
        return 1

    print()
    for side, label in [("ts", "Node"), ("bun", "Bun AOT")]:
        if side == "bun" and not with_bun:
            continue
        ratios = [ratio(r, side) for r in now_rows.values()]
        wins = sum(r > 1 for r in ratios)
        print(f"Rust vs {label}: {wins}/{len(ratios)} wins, "
              f"geometric mean {slower(statistics.geometric_mean(ratios))}.")
    if gains:
        geo_gain = math.exp(sum(map(math.log, gains)) / len(gains))
        print(f"Against the baseline: {sum(g > 1 for g in gains)} better, "
              f"{sum(g < 1 for g in gains)} worse; geometric mean {change(geo_gain, 1)}.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
