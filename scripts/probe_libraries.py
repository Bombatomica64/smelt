#!/usr/bin/env python3
"""Drive the daily third-party "bug library" transpile probes and emit a report.

For each library listed in `.github/compat/libraries.json` (already checked out
and prepared under --work-dir), this script:

  1. runs `smelt probe --format json`, which attempts the whole-crate build and
     lowers every module of it, past the first failure, to enumerate the
     distinct blocker classes by category;
  2. if a Rust crate is emitted, runs `smelt rust-test-report --full` on it and
     records how many generated `cargo test` cases pass/fail.

Both answers are read as JSON. This script never reads Smelt's human-readable
diagnostics: it used to, and when their format changed every failing library
was reported with no abort file and no blocker from 2026-11-16 on.

It writes a single Markdown report to --output. Designed to run unattended in CI.

Because the report is auto-committed, the run must be able to tell "Smelt cannot
transpile this" from "this script learned nothing": a run with such a library,
or with a missing checkout, fails without touching the report -- see
`degenerate_probes`.

Check the libraries out with `scripts/checkout_probe_libraries.py` first; the
work dir must not live under `target/`, which CI restores from the cargo cache.

Usage:
    python3 scripts/probe_libraries.py \
        --config .github/compat/libraries.json \
        --fixtures .github/compat \
        --work-dir "$RUNNER_TEMP/library-probes" \
        --output blocker-logs/library-probes.md
"""
from __future__ import annotations
import argparse, datetime as dt, json, os, re, shutil, subprocess, sys
from collections import Counter, defaultdict

# What each `DiagnosticCategory` of crates/smelt-stdlib/src/category.rs means.
CATEGORIES = {
    "missing-stdlib": "a JS/Python builtin or stdlib API Smelt does not model yet "
                      "(an import of a package that is not installed counts here too)",
    "unsupported-lowering": "a language construct Smelt does not lower into Rust yet",
    "type-constraint": "source outside Smelt's typed subset, such as a missing annotation",
    "unresolved-reference": "a name that resolves to no declaration or known builtin",
}

# Seconds one `smelt` run may take. The slowest probe (ts-pattern) takes about
# five minutes with a debug `smelt`.
TIMEOUT = 40 * 60


# --- smelt invocation -----------------------------------------------------

def run_json(cmd, report_path, cwd):
    """Run a `smelt` command writing JSON to `report_path`: (document, error).

    Exactly one of the two is None: `error` says how the command failed to
    write the report.
    """
    if os.path.exists(report_path):
        os.remove(report_path)
    try:
        done = subprocess.run([*cmd, "--format", "json", "--output", report_path],
                              capture_output=True, text=True, cwd=cwd, timeout=TIMEOUT)
    except subprocess.TimeoutExpired:
        return None, f"`smelt {cmd[1]}` was still running after {TIMEOUT}s"
    if not os.path.isfile(report_path):
        last = (done.stderr.strip().splitlines() or ["no output"])[-1]
        return None, f"`smelt {cmd[1]}` exited with {done.returncode} and wrote no report: {last}"
    with open(report_path, encoding="utf-8") as handle:
        return json.load(handle), None


def blocker_result(document, lib_dir):
    """The part of a probe result `smelt probe`'s JSON `document` describes."""
    result = {"transpile": document["transpiled"]}
    if not document["transpiled"]:
        result.update(
            abort_file=document.get("abort_file", "(unknown)").replace(lib_dir + "/", ""),
            files_scanned=document["files_scanned"],
            files_with_errors=document["files_with_blockers"],
            categories=document["category_counts"],
            classes=[{"class": blocker["shape"], "occurrences": blocker["occurrences"],
                      "files": blocker["files"], "category": blocker["category"]}
                     for blocker in document["blockers"]],
        )
    return result


def suite_result(document):
    """The part of a probe result a `rust-test-report` JSON `document` describes."""
    suite = document["full"]["run"]
    counts = suite.get("counts")
    if counts:
        return {"passed": counts["passed"], "failed": counts["failed"]}
    errors = [line for line in suite["excerpt"] if line.lstrip().startswith("error")]
    return {"tests_not_run": errors[0].strip() if errors else "cargo printed no test result"}


def probe_library(smelt_bin, smelt_root, lib, work_dir, fixtures_dir):
    """Probe one library and return its probe result dict."""
    name = lib["name"]
    lib_dir = os.path.abspath(os.path.join(work_dir, name))
    fixture = os.path.join(fixtures_dir, name, "Smelt.toml")
    manifest = os.path.join(lib_dir, "Smelt.toml")
    shutil.copy(fixture, manifest)
    res = {key: lib[key] for key in ("name", "repo", "ref", "lang", "roots")}

    # The probe measures how far LOWERING gets. Most libraries are checked out
    # without their dependencies, so an import of one is unresolved for the
    # checker; whether a library type-checks is the type gate's question,
    # measured by the CI regression jobs. The checker's errors stay warnings.
    document, error = run_json(
        [smelt_bin, "probe", "--allow-type-errors", "--manifest-path", manifest],
        os.path.join(lib_dir, "_probe.json"), smelt_root)
    if error:
        return {**res, "transpile": False, "probe_error": error}
    res.update(blocker_result(document, lib_dir))
    if res["transpile"]:
        # No `--build-manifest`: the crate was just emitted, and that rebuild
        # applies the type gate, which refuses most of these libraries.
        with open(fixture, encoding="utf-8") as handle:
            target = re.search(r'^target\s*=\s*"([^"]+)"', handle.read(), re.MULTILINE).group(1)
        document, error = run_json(
            [smelt_bin, "rust-test-report", "--full", "--suppress-warnings",
             "--cargo-manifest", os.path.normpath(os.path.join(lib_dir, target, "Cargo.toml"))],
            os.path.join(lib_dir, "_test_report.json"), smelt_root)
        res.update({"probe_error": error} if error else suite_result(document))
    return res


# --- report rendering -----------------------------------------------------

def cell(text, limit=100):
    """`text` cut to `limit` characters and safe inside a Markdown table cell."""
    return text[:limit].replace("|", "\\|")


def tests_cell(res):
    """How a transpiled library's generated tests did."""
    if "passed" in res:
        return f"{res['passed']} / {res['failed']}"
    return f"did not run: {cell(res['tests_not_run'])}"


def render(results, date_str, limit=14):
    """Render the probe results as the Markdown report, `limit` classes per library."""
    L = []
    w = L.append
    w("# Bug-library transpile probes (TypeScript + Python)")
    w("")
    w(f"_Generated {date_str} by the `library-probes` workflow "
      "(`scripts/probe_libraries.py`)._")
    w("")
    w("Each library is checked out at a pinned ref (see "
      "`.github/compat/libraries.json`), prepared as the CI regression jobs prepare it "
      "(`scripts/ci_corpus.py`), given its `.github/compat/<name>/Smelt.toml`, "
      "and run through `smelt probe`. If a crate is emitted, its generated `cargo test` "
      "suite is run and counted. Otherwise the probe lowers the modules its entries and "
      "tests reach, past the first failure, to enumerate the distinct blocker classes. "
      "An abort at `(specialization: ...)` means the library's definition-time Python "
      "could not be run, usually because a dependency is not installed; what needed it is "
      "then counted as `definition-time metaprogramming ... requires host-runtime "
      "specialization`.")
    w("")
    w("**Blocker categories** (decided by the compiler, "
      "`crates/smelt-stdlib/src/category.rs`):")
    for name, meaning in CATEGORIES.items():
        w(f"- **{name}** — {meaning}.")
    w("")

    # summary
    w("## Summary")
    w("")
    w("| Library | Lang | Transpile | Tests (pass/fail) | First abort | Blocker classes "
      "| Occurrences by category |")
    w("| --- | --- | --- | --- | --- | ---: | --- |")
    for r in results:
        link = f"[{r['name']}](https://github.com/{r['repo']}) | {r['lang'].upper()}"
        if r["transpile"]:
            w(f"| {link} | **yes** | {tests_cell(r)} | — | — | — |")
        else:
            by_count = sorted(r["categories"].items(), key=lambda kv: (-kv[1], kv[0]))
            counts = ", ".join(f"{name} {count}" for name, count in by_count)
            w(f"| {link} | **no** | n/a | `{cell(r['abort_file'])}` | {len(r['classes'])} "
              f"| {counts} |")
    w("")

    # per-library detail
    for r in results:
        w(f"## {r['name']}")
        w("")
        w(f"- Source: `{r['repo']}` @ `{r['ref'][:12]}`")
        if r["transpile"]:
            w("- Transpile: **yes** — Rust crate emitted")
            if "passed" in r:
                w(f"- Generated `cargo test`: **{r['passed']} passed / {r['failed']} failed**")
            else:
                w(f"- Generated `cargo test`: did not run ({r['tests_not_run']})")
            w("")
            continue
        w(f"- Transpile: **no** — `smelt build` aborts at `{r['abort_file']}`")
        w("- Tests passing: **n/a** (no Rust crate emitted)")
        w(f"- Source files: {r['files_scanned']} · with blockers: {r['files_with_errors']}")
        w("")
        w("| Occurrences | Files | Category | Blocker class |")
        w("| ---: | ---: | --- | --- |")
        for c in r["classes"][:limit]:
            w(f"| {c['occurrences']} | {c['files']} | {c['category']} | {cell(c['class'])} |")
        if len(r["classes"]) > limit:
            w("")
            w(f"{len(r['classes']) - limit} less frequent classes are not listed.")
        w("")

    # cross-cutting: highest-leverage gaps
    libs, occ = defaultdict(set), Counter()
    for r in results:
        for c in r.get("classes", []):
            key = (c["class"], c["category"])
            libs[key].add(r["name"])
            occ[key] += c["occurrences"]
    ranked = sorted(libs, key=lambda key: (-len(libs[key]), -occ[key], key))
    multi = [key for key in ranked if len(libs[key]) >= 2]
    if multi:
        w("## Highest-leverage gaps")
        w("")
        w("Blocker classes hit by more than one probed library; fixing these unlocks the "
          "most surface.")
        w("")
        w("| Libraries hit | Total occ. | Category | Blocker class |")
        w("| ---: | ---: | --- | --- |")
        for key in multi:
            names = ", ".join(sorted(libs[key]))
            w(f"| {len(libs[key])} ({names}) | {occ[key]} | {key[1]} | {cell(key[0])} |")
        w("")
    return "\n".join(L) + "\n"


# --- degenerate-run detection ---------------------------------------------

def degenerate_probes(results, missing, expected):
    """Describe every way this run failed to actually probe anything.

    A library Smelt cannot transpile always leaves evidence: the file the build
    stopped at, or blocker classes. One with neither was not measured, and
    committing it overwrites a real measurement with a plausible-looking row.
    This returns human-readable reasons; an empty list means the run is
    trustworthy.
    """
    problems = []
    if missing:
        problems.append(f"{len(missing)} of {expected} libraries were not checked out: "
                        f"{', '.join(missing)}")
    if not results:
        problems.append("no library was probed at all")
    for r in results:
        if "probe_error" in r:
            problems.append(f"{r['name']}: {r['probe_error']}")
        elif r["transpile"]:
            continue
        elif r.get("files_scanned", 0) == 0:
            problems.append(f"{r['name']}: aborted at {r.get('abort_file', '(unknown)')} and "
                            f"scanned 0 source files -- the checkout is empty or its "
                            f"`roots` {r['roots']} are wrong")
        elif r.get("abort_file", "(unknown)") == "(unknown)" and not r.get("classes"):
            problems.append(f"{r['name']}: does not transpile, but the probe found neither the "
                            f"file it aborts at nor any blocker in {r['files_scanned']} files")
    return problems


# --- main -----------------------------------------------------------------

def main():
    """Probe every configured library and write the Markdown report to --output."""
    ap = argparse.ArgumentParser()
    ap.add_argument("--config", default=".github/compat/libraries.json")
    ap.add_argument("--fixtures", default=".github/compat")
    ap.add_argument("--work-dir", default=".library-probes")
    ap.add_argument("--output", default="blocker-logs/library-probes.md")
    ap.add_argument("--smelt-bin", default=os.environ.get("SMELT_BIN", "target/debug/smelt"))
    ap.add_argument("--smelt-root", default=os.environ.get("SMELT_ROOT", os.getcwd()))
    ap.add_argument("--date", default=dt.date.today().isoformat())
    ap.add_argument("--allow-degenerate", action="store_true",
                    help="write the report without the libraries that were missing or not "
                         "measured (default: fail without touching the report)")
    args = ap.parse_args()

    smelt_bin = os.path.abspath(args.smelt_bin)
    config = json.load(open(args.config))
    libraries = config["libraries"]
    results, missing = [], []
    for lib in libraries:
        lib_dir = os.path.join(args.work_dir, lib["name"])
        if not os.path.isdir(lib_dir):
            missing.append(lib["name"])
            print(f"!! {lib['name']}: not checked out at {lib_dir}", file=sys.stderr)
            continue
        print(f">> probing {lib['name']} ...", file=sys.stderr)
        results.append(probe_library(smelt_bin, args.smelt_root, lib, args.work_dir, args.fixtures))

    problems = degenerate_probes(results, missing, len(libraries))
    if problems and not args.allow_degenerate:
        for p in problems:
            print(f"!! {p}", file=sys.stderr)
        print("!! refusing to write a report from a degenerate probe run; the previous "
              "report is left in place. Pass --allow-degenerate to override.", file=sys.stderr)
        return 1

    results = [r for r in results if "probe_error" not in r]
    os.makedirs(os.path.dirname(args.output) or ".", exist_ok=True)
    open(args.output, "w").write(render(results, args.date))
    print(f"wrote {args.output} ({len(results)} libraries)", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
