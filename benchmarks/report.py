#!/usr/bin/env python3
"""Turn `benchmarks/results/results.json` into a readable Markdown report.

Publish timings only for cases whose runners agree on every checksum.
Report Rust throughput relative to each engine, with geometric means and
the observed range. Peak RSS includes the process's idle footprint.

Usage:
    python3 benchmarks/report.py [--in results.json] [--out benchmarks/RESULTS.md]
"""
from __future__ import annotations

import argparse
import json
import pathlib
import statistics

from results_check import problems, row_errors

ROOT = pathlib.Path(__file__).resolve().parent.parent
BENCH = ROOT / "benchmarks"


def human_ops(v: float) -> str:
    """Format ops/s with a fixed number of significant digits, not decimals."""
    if v >= 1000:
        return f"{v:,.0f}"
    if v >= 10:
        return f"{v:.1f}"
    if v >= 1:
        return f"{v:.2f}"
    return f"{v:.3f}"


def mib(v: float | int | None) -> str:
    """Format a byte count as MiB for the report, or an em dash when unknown."""
    if v is None or v < 0:
        return "—"
    return f"{v / (1024 * 1024):.1f}"


def ratio_str(r: float) -> str:
    """Format a Rust/TS throughput ratio.

    Ratios here span five orders of magnitude, so a fixed `.2f` collapses almost
    every row to a meaningless `0.00×`. Below parity the reciprocal is the readable
    form, and that is what gets shown.
    """
    if r >= 1:
        return f"**{r:.2f}× faster**"
    inv = 1 / r
    if inv < 10:
        return f"{inv:.1f}× slower"
    return f"{inv:,.0f}× slower"


def per_op_retained(row: dict, base_rs: int | None) -> str:
    """Peak RSS above the idle baseline, divided by iterations.

    A workload that frees what it allocates holds a roughly constant peak no matter
    how long it runs, so this number is near zero. A large value means memory is
    being retained per call — the signature of a leak rather than a footprint.
    """
    rs = row.get("rust")
    if not rs or base_rs is None or not rs.get("iterations"):
        return "—"
    delta = rs["peak_rss_bytes"] - base_rs
    per_op = delta / rs["iterations"]
    if per_op < 1024:
        return f"{per_op:.0f} B"
    return f"{per_op / 1024:,.0f} KiB"


def spread(observations: list[float] | None) -> str:
    """Best/worst ops/s across repeats, as a percentage, to expose machine noise."""
    if not observations or len(observations) < 2:
        return "—"
    lo, hi = min(observations), max(observations)
    if lo <= 0:
        return "—"
    return f"{(hi / lo - 1) * 100:.0f}%"


def library_section(lib: str, rows: list[dict], baselines: dict, with_bun: bool) -> list[str]:
    """Render the Markdown section for one library from its result rows and baselines."""
    out: list[str] = [f"### {lib}", ""]

    base_ts = (baselines.get(lib, {}).get("ts") or {}).get("peak_rss_bytes")
    base_bun = (baselines.get(lib, {}).get("bun") or {}).get("peak_rss_bytes")
    base_rs = (baselines.get(lib, {}).get("rust") or {}).get("peak_rss_bytes")
    out += [
        "Idle footprint — the process with the library loaded and no work done:",
        "",
        "| Side | Peak RSS (MiB) |",
        "| --- | ---: |",
        f"| TypeScript (Node) | {mib(base_ts)} |",
        *([f"| Bun AOT | {mib(base_bun)} |"] if with_bun else []),
        f"| Generated Rust | {mib(base_rs)} |",
        "",
    ]

    valid = [r for r in rows if not row_errors(r, with_bun)]
    matched = [r for r in valid if r.get("ts")]
    rust_only = [r for r in valid if not r.get("ts")]
    engines = [("ts", "Node")]
    if with_bun:
        engines.append(("bun", "Bun AOT"))

    out += [
        "| Case | Engine | JS ops/s | Rust ops/s | Rust vs JS | JS peak RSS | Rust peak RSS | "
        "Rust retained/op | JS noise | Rust noise |",
        "| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
    ]
    for r in matched:
        rs = r["rust"]
        for side, label in engines:
            js = r[side]
            ratio = rs["ops_per_sec"] / js["ops_per_sec"]
            out.append(
                f"| `{r['case']}` | {label} | {human_ops(js['ops_per_sec'])} | {human_ops(rs['ops_per_sec'])} | "
                f"{ratio_str(ratio)} | {mib(js['peak_rss_bytes'])} | {mib(rs['peak_rss_bytes'])} | "
                f"{per_op_retained(r, base_rs)} | {spread(r.get(side + '_observations'))} | "
                f"{spread(r.get('rust_observations'))} |"
            )
    out.append("")
    if matched:
        for side, label in engines:
            ratios = [r["rust"]["ops_per_sec"] / r[side]["ops_per_sec"] for r in matched]
            geo = statistics.geometric_mean(ratios)
            faster = sum(1 for x in ratios if x > 1)
            out += [f"Rust vs {label} across {len(ratios)} cases averaged {ratio_str(geo)} "
                    f"(geometric mean, {faster} wins).", ""]

    if rust_only:
        out += ["Rust-only variants (no TypeScript twin — see the notes):", "",
                "| Case | Rust ops/s | Rust peak RSS |", "| --- | ---: | ---: |"]
        for r in rust_only:
            rs = r["rust"]
            out.append(f"| `{r['case']}` | {human_ops(rs['ops_per_sec'])} | "
                       f"{mib(rs['peak_rss_bytes'])} |")
        out.append("")

    return out


def main() -> int:
    """Render results.json into the Markdown report at --out (RESULTS.md by default)."""
    ap = argparse.ArgumentParser()
    ap.add_argument("--in", dest="src", default=str(BENCH / "results/results.json"))
    ap.add_argument("--out", default=str(BENCH / "RESULTS.md"))
    args = ap.parse_args()

    data = json.loads(pathlib.Path(args.src).read_text())
    meta = data["meta"]
    by_lib: dict[str, list[dict]] = {}
    for row in data["rows"]:
        by_lib.setdefault(row["lib"], []).append(row)

    lines = [
        "# TypeScript vs Smelt-generated Rust: library benchmarks",
        "",
        "_Generated by `benchmarks/report.py`._",
        "",
        f"- Generated: {meta['generated_at']}",
        f"- Smelt commit: {meta.get('commit', 'not recorded')}",
        f"- Load average (1/5/15 min) before / after: {meta.get('loadavg_before', 'not recorded')}"
        f" / {meta.get('loadavg_after', 'not recorded')}",
        f"- Repeats: {meta['repeats']} (each figure is the fastest of the repeats)",
        *(["- Quick run (150 ms warmup, 400 ms measurement)"] if meta.get("quick") else []),
        f"- Node: {meta['node']}",
        *([f"- Bun AOT: {meta['bun']}"] if "bun" in meta else []),
        f"- rustc: {meta['rustc']}",
        "",
        "See `benchmarks/README.md` for the methodology and for how to reproduce this,",
        "and `benchmarks/FINDINGS.md` for what these numbers point at in the emitter.",
        "",
    ]
    for lib in sorted(by_lib):
        lines += library_section(lib, by_lib[lib], data.get("baselines", {}), "bun" in meta)
    failures = problems(data)
    if failures:
        lines += ["## Failures", "", *(f"- {error}" for error in failures), ""]

    out = pathlib.Path(args.out)
    out.write_text("\n".join(lines))
    print(f">> wrote {out}")
    return int(bool(failures))


if __name__ == "__main__":
    raise SystemExit(main())
