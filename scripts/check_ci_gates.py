#!/usr/bin/env python3
"""Check that the CI workflows and test helpers still have teeth.

Static rules over the repository; each one names a way a gate has gone quiet
here before. Exits 1 and lists every violation.
"""

import glob
import json
import os
import pathlib
import re
import sys
import tomllib

import ci_affected_packages
import readme_results

# The only `continue-on-error` allowed. The compat report records the step's
# outcome as data in COMPAT.md, so its failure is read rather than hidden.
ALLOWED_CONTINUE_ON_ERROR = {("compat.yml", "generated-tests")}

STRICT_ENV = "SMELT_REQUIRE_SANDBOX"

# Jobs that run tool-backed tests on a runner holding the tools, per workflow.
STRICT_JOBS = {"ci.yml": ("sandbox", "test"), "coverage.yml": ("coverage",)}

# ci.yml compiles the workspace's tests in exactly one job and checks it (clippy,
# feature sets) in one more beside it; every other job runs what `build` built.
# A workspace compile anywhere else is the waste the layout removed, and a
# `cargo nextest run` without the archive's metadata would quietly compile.
BUILD_JOB = "build"
LINT_JOB = "lint"
COMPILING_JOBS = (BUILD_JOB, LINT_JOB)

# The library regression jobs: each must generate its corpus through
# scripts/ci_corpus.py, the generation `corpus-gen` compares with main's.
REGRESSION_JOBS = {
    "remeda-regression": "remeda",
    "radash-regression": "radash",
    "ts-pattern-build": "ts-pattern",
    "date-fns-build": "date-fns",
    "hono": "hono",
    "es-toolkit-regression": "es-toolkit",
}

# What proofs.yml must watch: the proofs, and the Rust they model.
PROOF_PATHS = (
    "proofs/**",
    "crates/smelt-mir/src/opt/index_bounds/**",
    "crates/smelt-mir/src/opt/integer_range.rs",
    "scripts/check_proofs.py",
    ".github/compat/libraries.json",
)
WORKSPACE_COMPILE = re.compile(r"\bcargo (?:\+\S+ )?(?:build|check|clippy|test|nextest archive)\b")

# The committed erasure baselines, each held by one blocking report step: the
# ones the README's results tables show, and the Python examples' typedness.
ERASURE_BASELINE = re.compile(r"blocker-logs/(?:smelt-unknown|typedness)-baseline[\w-]*\.json")
ERASURE_BASELINES = sorted({row[1] for row in (*readme_results.TYPEDNESS_BASELINES,
                                               *readme_results.UNKNOWN_BASELINES)}
                           | {"blocker-logs/typedness-baseline-python.json"})

# The parity manifest (tests/common/parity_cache.rs) lets a run skip checks that
# main's FULL run passed. It may only be read by an unlabelled pull request, and
# only be saved from main after every shard passed.
MANIFEST_READ_IF = "if: ${{ github.event_name == 'pull_request' && needs.build.outputs.full == 'false' }}"
MANIFEST_SAVE_IF = "if: ${{ github.event_name == 'push' && github.ref == 'refs/heads/main' }}"
MANIFEST_JOB = "parity-manifest"

# The nightly run, and a dispatched one on request, compile all (scripts/kept_programs.py),
# and start `smelt` for each test (tests/common/smelt_server/pool.rs).
NOT_NIGHTLY_IF = "if: ${{ github.event_name != 'schedule' && !inputs.compile-everything }}"

# The selector of the one test binary that holds every runtime tier.
TIER_FILTER = "binary_id(smelt-codegen-rust::runtime_tiers)"

# The selector of the random programs compared with Node.
RANDOM_PROGRAMS_FILTER = "binary_id(smelt-codegen-rust::random_programs)"

# Versions and commits that belong in .github/compat/libraries.json.
LITERAL_PINS = (
    re.compile(r"typescript@\d[\w.]*"),
    re.compile(r"node-version: ['\"]?\d[\w.]*"),
    re.compile(r"\b[0-9a-f]{40}\b"),
)

# A probe for a tool followed by a bare return: a skip nobody can see or forbid.
SILENT_SKIP = re.compile(
    r"(?:discovered_\w+\(\)|_environment\(\w+\)\?|\.availability\(\)[^{;]*"
    r"|\.is_file\(\)|\.is_err\(\)|node_runs_typescript\(\)|python_runs_corpus\(\)"
    r"|npm_available\(\))"
    r"[^{;]*(?:else\s*)?\{\s*return(?: Ok\(\(\)\))?;\s*\}"
)


def job_blocks(text):
    """Split a workflow into {job id: text}, by two-space-indented job keys."""
    start = text.find("\njobs:\n")
    if start < 0:
        return {}
    body = text[start:]
    matches = list(re.finditer(r"^  ([A-Za-z0-9_-]+):\n", body, re.MULTILINE))
    blocks = {}
    for index, match in enumerate(matches):
        end = matches[index + 1].start() if index + 1 < len(matches) else len(body)
        blocks[match.group(1)] = body[match.start():end]
    return blocks


def step_id_of(text, offset):
    """The `id:` of the workflow step holding `offset`, or its `name:`, or ''."""
    head = text[:offset]
    start = head.rfind("\n      - ")
    step = text[start:text.find("\n      - ", offset) if "\n      - " in text[offset:] else len(text)]
    match = re.search(r"^\s+id: (\S+)", step, re.MULTILINE) or re.search(
        r"name: (.+)$", step, re.MULTILINE)
    return match.group(1) if match else ""


def pin_violations(name, text):
    """A version or commit spelled in a workflow instead of libraries.json."""
    found = []
    for pattern in LITERAL_PINS:
        for match in pattern.finditer(text):
            line = text.count("\n", 0, match.start()) + 1
            found.append(f"{name}:{line}: `{match.group(0)}` belongs in libraries.json")
    if "dtolnay/rust-toolchain@stable" in text:
        found.append(f"{name}: installs `stable`; use ./.github/actions/setup-rust")
    return found


def tier_violations(on_disk, ci_text):
    """Every runtime tier on disk is run: ci.yml selects the binary that holds them all."""
    job = job_blocks(ci_text).get("runtime-tiers", "")
    if TIER_FILTER in job and "--run-ignored only" in job:
        return []
    return [f"ci.yml: job `runtime-tiers` no longer runs every runtime tier "
            f"(`--run-ignored only -E '{TIER_FILTER}'`); {len(on_disk)} tier(s) on disk"]


def random_program_violations(jobs):
    """The large random-program run is `#[ignore]`d, so only this job reaches it."""
    job = jobs.get("random-programs", "")
    if RANDOM_PROGRAMS_FILTER in job and "--run-ignored only" in job and f"{STRICT_ENV}:" in job:
        return []
    return ["ci.yml: job `random-programs` no longer compares the large random-program run with Node "
            f"(`{STRICT_ENV}`, `--run-ignored only -E '{RANDOM_PROGRAMS_FILTER}'`)"]


def undeclared_test_modules(binary_dir, main_text, module_files, stray_tiers=()):
    """Module files of a multi-file test binary that no test runs.

    A directory test binary (`tests/<name>/main.rs`) compiles only the modules
    its `main.rs` declares, so a file added beside it and never declared is
    silently never built or run. `stray_tiers` are top-level `tests/*_runtime.rs`
    files: each would be a binary of its own that the runtime-tiers job does
    not select.
    """
    declared = set(re.findall(r"(?m)^\s*mod ([a-z0-9_]+);", main_text))
    found = [f"{binary_dir}/{stem}.rs is not declared (`mod {stem};`) in {binary_dir}/main.rs, "
             "so its tests never build or run"
             for stem in sorted(module_files) if stem not in declared]
    found += [f"{path} is a test binary of its own that the runtime-tiers job does not run; "
              "move it into crates/smelt-codegen-rust/tests/runtime_tiers/ as a module"
              for path in sorted(stray_tiers)]
    return found


def compile_violations(jobs):
    """Workspace compiles outside ci.yml's build job, and nextest runs that would compile."""
    found = []
    for job, text in jobs.items():
        joined = text.replace("\\\n", " ")
        for line in joined.splitlines():
            command = line.split("#", 1)[0]
            if re.match(r"\s*(?:- )?name:", command) or re.search(r"\becho\b.*\bcargo\b", command):
                continue
            if job not in COMPILING_JOBS and WORKSPACE_COMPILE.search(command) \
                    and "--manifest-path" not in command:
                found.append(f"ci.yml: job `{job}` compiles the workspace; only "
                             f"{' and '.join(f'`{name}`' for name in COMPILING_JOBS)} may")
            if "cargo nextest run" in command and "$NEXTEST_META" not in command:
                found.append(f"ci.yml: job `{job}` runs nextest without the archive ($NEXTEST_META)")
    return found


def parity_manifest_violations(name, text):
    """Where a workflow could skip parity checks, or list ones main never passed."""
    found = []
    if re.search(r"\bSMELT_PARITY_CACHE\b", text):
        found.append(f"{name}: sets SMELT_PARITY_CACHE; the mutable parity cache stays off in CI")
    head, *_ = text.split("\njobs:\n", 1)
    if "SMELT_PARITY_MANIFEST_READ" in head:
        found.append(f"{name}: reads the parity manifest in every job")
    for job, block in job_blocks(text).items():
        settings, *steps = re.split(r"(?m)^      - ", block)
        if "SMELT_PARITY_MANIFEST_READ" in settings:
            found.append(f"{name}: job `{job}` reads the parity manifest in every run")
        for step in steps:
            if "SMELT_PARITY_MANIFEST_READ" in step and MANIFEST_READ_IF not in step:
                found.append(f"{name}: job `{job}` reads the parity manifest outside an unlabelled "
                             f"pull request (`{MANIFEST_READ_IF}`)")
            if re.search(r"uses: actions/cache(?:/save)?@", step) and "target/parity" in step \
                    and (name, job) != ("ci.yml", MANIFEST_JOB):
                found.append(f"{name}: job `{job}` saves a parity manifest; only `{MANIFEST_JOB}` may")
        if (name, job) == ("ci.yml", MANIFEST_JOB) \
                and ("\n    needs: test\n" not in settings or f"\n    {MANIFEST_SAVE_IF}\n" not in settings):
            found.append(f"ci.yml: job `{MANIFEST_JOB}` saves a manifest that main's test shards did not all "
                         f"pass (`needs: test`, `{MANIFEST_SAVE_IF}`)")
    return found


def kept_program_violations(name, text):
    """Where a run could take what main did not compile, or the nightly run not start afresh."""
    found = []
    for job, block in job_blocks(text).items():
        for step in re.split(r"(?m)^      - ", block)[1:]:
            if "upload-artifact" in step and "kept-programs" in step and MANIFEST_SAVE_IF not in step:
                found.append(f"{name}: job `{job}` stores programs outside a push to main (`{MANIFEST_SAVE_IF}`)")
            if "kept_programs.py fetch" in step and NOT_NIGHTLY_IF not in step:
                found.append(f"{name}: job `{job}` reuses programs in the run that compiles everything "
                             f"(`{NOT_NIGHTLY_IF}`)")
            if "SMELT_SHARED_SERVERS" in step and NOT_NIGHTLY_IF not in step:
                found.append(f"{name}: job `{job}` shares servers in the run that shows what depends on them "
                             f"(`{NOT_NIGHTLY_IF}`)")
    return found


def workflow_violations(name, text):
    """Rules on one workflow's text."""
    found = pin_violations(name, text) + parity_manifest_violations(name, text) + kept_program_violations(name, text)
    for match in re.finditer(r"^\s+continue-on-error:", text, re.MULTILINE):
        step = step_id_of(text, match.start())
        if (name, step) not in ALLOWED_CONTINUE_ON_ERROR:
            found.append(f"{name}: `continue-on-error` hides step `{step}`")
    jobs = job_blocks(text)
    for job in STRICT_JOBS.get(name, ()):
        if f"{STRICT_ENV}:" not in jobs.get(job, ""):
            found.append(f"{name}: job `{job}` runs tool-backed tests without {STRICT_ENV}")
    if name != "ci.yml":
        return found
    build = jobs.get(BUILD_JOB, "")
    lint = jobs.get(LINT_JOB, "")
    if "check_clippy_ratchet.py" not in lint or "cargo clippy --workspace --all-targets" not in lint:
        found.append("ci.yml: job `lint` no longer runs the clippy ratchet over every target")
    if "--lib --no-default-features" not in lint:
        found.append("ci.yml: job `lint` no longer compiles the TypeScript-only feature set")
    if "needs:" in lint:
        found.append("ci.yml: job `lint` waits on another job; it runs beside `build`")
    if "cargo test --doc" not in build:
        found.append("ci.yml: job `build` no longer runs the doctests nextest skips")
    test = jobs.get("test", "")
    shards = re.search(r"shard: \[([\d, ]+)\]", test)
    total = len(shards.group(1).split(",")) if shards else 0
    run = re.search(r"cargo nextest run (?:.*\\\n)*.*", test)
    if run is None or f"--partition hash:${{{{ matrix.shard }}}}/{total} " not in run.group() + " " \
            or re.search(r" -E | --filter", run.group()):
        found.append("ci.yml: job `test` no longer runs every archived test on one of its shards")
    if "cargo fmt --all -- --check" not in jobs.get("ci-gates", ""):
        found.append("ci.yml: job `ci-gates` no longer checks formatting")
    if "scripts/publish-crates.sh" not in jobs.get("package", ""):
        found.append("ci.yml: job `package` no longer dry-runs packaging")
    gate = jobs.get("es-toolkit-regression", "")
    if "runtime-ratchet" not in gate:
        found.append("ci.yml: job `es-toolkit-regression` no longer runs the runtime ratchet")
    if "compile-pin" not in jobs.get("hono", ""):
        found.append("ci.yml: job `hono` no longer pins its test build")
    found += corpus_identity_violations(jobs)
    found += baseline_report_violations(jobs)
    found += compile_violations(jobs)
    found += random_program_violations(jobs)
    return found


def proof_violations(text, root):
    """proofs.yml still checks the proofs, and still starts when what they model changes.

    A path filter that names a file which moved starts nothing, and an absent
    run looks like no failure.
    """
    found = []
    if "scripts/check_proofs.py --build" not in text:
        found.append("proofs.yml: no longer runs scripts/check_proofs.py")
    for path in PROOF_PATHS:
        if f"- '{path}'" not in text:
            found.append(f"proofs.yml: does not start on a change to {path}")
        if not os.path.exists(os.path.join(root, path.removesuffix("/**"))):
            found.append(f"proofs.yml: {path} is gone; point PROOF_PATHS and the workflow at its new place")
    return found


def baseline_report_violations(jobs):
    """Every erasure baseline is compared by a step that blocks on a rise.

    Remeda's two reports ended in `|| true`; its typedness baseline fell 36
    records behind `main` with every run green.
    """
    found = []
    compared = set()
    for job, text in jobs.items():
        for step in re.split(r"(?m)^      - ", text)[1:]:
            command = "\n".join(line.split("#", 1)[0] for line in step.splitlines())
            for baseline in ERASURE_BASELINE.findall(command):
                compared.add(baseline)
                if "--fail-on-regression" not in command or "|| true" in command:
                    found.append(f"ci.yml: job `{job}` compares {baseline} without blocking on a rise "
                                 "(`--fail-on-regression`, no `|| true`)")
    found += [f"ci.yml: no step compares {baseline}"
              for baseline in ERASURE_BASELINES if baseline not in compared]
    return found


def corpus_identity_violations(jobs):
    """The corpus byte-identity check still compares what the regression jobs compile.

    `corpus-gen` regenerates every corpus and uploads main's; `corpus-identity`
    fails an unchecked change to it. Both hold only while every regression
    job generates through the same scripts/ci_corpus.py entry.
    """
    found = []
    gen = jobs.get("corpus-gen", "")
    if "ci_corpus.py generate" not in gen or "ci_corpus.py diff" not in gen \
            or "name: corpus-gen-${{ matrix.library }}" not in gen:
        found.append("ci.yml: job `corpus-gen` no longer generates, uploads (main) and compares "
                     "(elsewhere) every corpus")
    if "ci_corpus.py report" not in jobs.get("corpus-identity", ""):
        found.append("ci.yml: job `corpus-identity` no longer reports, or fails, a corpus change")
    for job, library in REGRESSION_JOBS.items():
        if f"ci_corpus.py generate {library}" not in jobs.get(job, ""):
            found.append(f"ci.yml: job `{job}` no longer generates {library} through "
                         "scripts/ci_corpus.py, so corpus-gen compares a different generation")
    return found


def test_source_violations(path, text):
    """Rules on one Rust test source."""
    found = []
    for match in SILENT_SKIP.finditer(text):
        line = text.count("\n", 0, match.start()) + 1
        found.append(f"{path}:{line}: a tool probe returns without `missing_prerequisite`")
    return found


def examples_erasure_violations(baseline):
    """The examples' avoidable erasure is a hard zero, not a ratchet.

    `--fail-on-regression` compares a scan with the baseline file the same PR
    carries, so a rise committed together with a re-snapshot would pass it.
    `CLAUDE.md` makes the examples row a hard invariant: the committed baseline
    itself must hold no avoidable erasure.
    """
    avoidable = baseline.get("category_totals", {}).get("avoidable-erasure", 0)
    if avoidable:
        return [f"blocker-logs/smelt-unknown-baseline.json: the examples hold {avoidable} avoidable "
                "erasure(s); the examples invariant is 0, so fix the source instead of re-snapshotting"]
    return []


def uncovered_reads(root: pathlib.Path) -> list[str]:
    """Reads of a repository-root directory by a crate `PATH_RULES` does not select.

    Scans every workspace crate's Rust sources (`crates/<crate>/**/*.rs`, test
    fixtures aside) for a string literal naming a top-level directory outside
    `crates/`: `"../../examples"` (relative to the crate) or `"examples/..."`
    (relative to the workspace root). Each hit must be covered by a
    `PATH_RULES` entry for that directory listing the crate, or a change
    confined to the directory would skip the crate's tests. Returns one message
    per uncovered (directory, crate) pair.
    """
    tops = sorted(
        entry.name for entry in root.iterdir()
        if entry.is_dir() and not entry.name.startswith(".") and entry.name not in ("crates", "target")
    )
    if not tops:
        return []
    alternatives = "|".join(re.escape(name) for name in tops)
    literal = re.compile(rf'"(?:(?:\.\./)+({alternatives})(?:/|")|({alternatives})/)')
    found: set[tuple[str, str]] = set()
    for path in sorted((root / "crates").glob("*/**/*.rs")):
        relative = path.relative_to(root).as_posix()
        if "/fixtures/" in relative:
            continue
        crate = relative.split("/")[1]
        for match in literal.finditer(path.read_text(encoding="utf-8", errors="replace")):
            directory = match.group(1) or match.group(2)
            if crate not in ci_affected_packages.PATH_RULES.get(f"{directory}/", ()):
                found.add((directory, crate))
    return [
        f"crates/{crate} reads `{directory}/`, but PATH_RULES does not select it for a "
        f"change there (scripts/ci_affected_packages.py)"
        for directory, crate in sorted(found)
    ]


def workspace_metadata(root: pathlib.Path) -> dict:
    """What `cargo metadata --no-deps` says of the members and what they depend on.

    Read from the manifests, since the gates run before Rust is set up.
    """
    packages = []
    for member in tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["members"]:
        path = root / member / "Cargo.toml"
        manifest = tomllib.loads(path.read_text(encoding="utf-8"))
        tables = [manifest, *manifest.get("target", {}).values()]
        packages.append({
            "id": member, "name": manifest["package"]["name"], "manifest_path": str(path),
            "dependencies": [
                {"name": name} for table in tables
                for kind in ("dependencies", "dev-dependencies", "build-dependencies")
                for name in table.get(kind, {})
            ],
        })
    return {"workspace_root": str(root), "workspace_members": [p["id"] for p in packages],
            "packages": packages}


def uncovered_sibling_reads(root: pathlib.Path) -> list[str]:
    """Reads of another crate's file that a change of the file would not test.

    Scans the members' Rust sources (test fixtures aside) for a string literal
    naming a path in another crate: `"../../smelt-mir/x"` or `"crates/smelt-mir/x"`.
    The reader must be among the packages a change of that path selects, by a
    dependency or by a `PATH_RULES` entry.
    """
    directories, dependents = ci_affected_packages.workspace_graph(workspace_metadata(root))
    crates = "|".join(sorted(re.escape(entry.name) for entry in (root / "crates").iterdir()))
    literal = re.compile(rf'"(?:/?(?:\.\./)+(?:crates/)?|crates/)((?:{crates})/[^"]*)"')
    found = set()
    for reader, directory in directories.items():
        for path in (root / directory).glob("**/*.rs"):
            if "fixtures" in path.relative_to(root).parts:
                continue
            for match in literal.finditer(path.read_text(encoding="utf-8", errors="replace")):
                read = f"crates/{match.group(1)}"
                if reader not in ci_affected_packages.select([read], directories, dependents)[1]:
                    found.add(f"{reader} reads `{read}`, but a change there does not select it: add "
                              "it to PATH_RULES (scripts/ci_affected_packages.py)")
    return sorted(found)


def main():
    """Check the repository the script lives in; return the exit status."""
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    violations = []
    for path in sorted(glob.glob(os.path.join(root, ".github/workflows/*.yml"))):
        with open(path, encoding="utf-8") as handle:
            violations += workflow_violations(os.path.basename(path), handle.read())
    with open(os.path.join(root, ".github/workflows/proofs.yml"), encoding="utf-8") as handle:
        violations += proof_violations(handle.read(), root)
    for path in sorted(glob.glob(os.path.join(root, ".github/actions/*/action.yml"))):
        with open(path, encoding="utf-8") as handle:
            violations += pin_violations(os.path.relpath(path, root), handle.read())
    tiers = glob.glob(os.path.join(root, "crates/smelt-codegen-rust/tests/runtime_tiers/*_runtime.rs"))
    with open(os.path.join(root, ".github/workflows/ci.yml"), encoding="utf-8") as ci:
        violations += tier_violations(
            [os.path.basename(path)[:-len(".rs")] for path in tiers], ci.read())
    stray = [os.path.relpath(path, root) for path in
             glob.glob(os.path.join(root, "crates/smelt-codegen-rust/tests/*_runtime.rs"))]
    for main_rs in sorted(glob.glob(os.path.join(root, "crates/*/tests/*/main.rs"))):
        binary_dir = os.path.dirname(main_rs)
        with open(main_rs, encoding="utf-8") as handle:
            violations += undeclared_test_modules(
                os.path.relpath(binary_dir, root), handle.read(),
                [os.path.basename(path)[:-len(".rs")]
                 for path in glob.glob(os.path.join(binary_dir, "*.rs")) if not path.endswith("/main.rs")],
                stray if binary_dir.endswith("/runtime_tiers") else ())
    tests = glob.glob(os.path.join(root, "crates/*/tests/**/*.rs"), recursive=True)
    for path in sorted(tests):
        if "/fixtures/" in path:
            continue
        with open(path, encoding="utf-8") as handle:
            violations += test_source_violations(os.path.relpath(path, root), handle.read())
    with open(os.path.join(root, "blocker-logs/smelt-unknown-baseline.json"),
              encoding="utf-8") as handle:
        violations += examples_erasure_violations(json.load(handle))
    violations += uncovered_reads(pathlib.Path(root))
    violations += uncovered_sibling_reads(pathlib.Path(root))
    for name in readme_results.stale_tables(root):
        violations.append(f"README.md: the `{name}` results table differs from its pins and "
                          "baselines; run `python3 scripts/readme_results.py --write`")
    if not os.path.islink(os.path.join(root, "CLAUDE.md")):
        violations.append("CLAUDE.md is not a symlink to AGENTS.md, so the two can drift")
    for violation in violations:
        print(violation)
    print(f"{len(violations)} violation(s).")
    return 1 if violations else 0


if __name__ == "__main__":
    sys.exit(main())
