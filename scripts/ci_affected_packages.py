#!/usr/bin/env python3
"""Select the workspace packages whose tests a change can affect.

Used by the `test` job of .github/workflows/ci.yml on pull requests. Given the
list of changed files, it prints the `cargo test` package arguments that cover
them:

* a file inside a workspace member's directory selects that member and every
  member that depends on it, directly or transitively (normal, dev and build
  dependencies alike), since their tests compile against it;
* a path in `PATH_RULES` also selects the members whose tests read it from
  outside their own crate, such as `examples/**` (golden-checked by
  `smelt-transpiler`) or the fixtures of another member;
* a file on the IGNORED list selects nothing: no `cargo test` reads it;
* ANY OTHER file (root `Cargo.toml`/`Cargo.lock`, the toolchain file, this
  script, the CI workflow, or a path this script does not know) selects the
  whole workspace. Unknown means "run everything", never "run nothing".

The selection is sound only if every file a test reads outside its own crate
is covered: through a Cargo dependency edge or through `PATH_RULES`.
`check_ci_gates.py` scans every crate's sources for the paths they name in
another crate or in `../../<dir>`, and fails when a change there would not
select the crate that names them.

Output (also written to `$GITHUB_OUTPUT` when set):
  mode=all|some|none
  args=<cargo test package arguments>   (`--workspace` or `-p a -p b ...`)

Usage: ci_affected_packages.py <changed-file-list | -> [--metadata <json>]
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
from pathlib import Path
from typing import Any

#: Paths no `cargo test` of the workspace reads. Changing only these runs no
#: tests in the PR `test` job (the jobs that do read them, such as the library
#: regression gates for `third_party/` and `blocker-logs/`, have their own
#: triggers). Directory entries end with `/`.
IGNORED = (
    "third_party/",
    "blocker-logs/",
    "devlog/",
    "site/",
    "skills/",
    "specs/",
    "benchmarks/",
    "crates/smelt-gui/",  # not a workspace member; its own workspace
    "corgi.toml",
    ".config/hakari.toml",  # read only by cargo-hakari; its output is crates/workspace-hack
    "justfile",
    "tombi.toml",
    ".github/workflows/compat.yml",
    ".github/workflows/library-probes.yml",
    ".github/workflows/pages.yml",
    ".github/workflows/proofs.yml",
    ".github/workflows/publish-crates.yml",
    ".github/workflows/publish-smelt.yml",
    ".github/workflows/coverage.yml",
    ".github/workflows/regressions-label.yml",
    ".github/workflows/shape-grid.yml",
)

#: Paths a member's tests read outside its own crate, beside those of the crates
#: it depends on. Directory entries end with `/`.
PATH_RULES: dict[str, tuple[str, ...]] = {
    "examples/": ("smelt-transpiler", "smelt-codegen-rust"),
    "crates/smelt-transpiler/tests/fixtures/": ("smelt-codegen-rust", "smelt-frontend-ts"),
    # What an edit of the suites concerns is a question to `runtime-edit` too.
    "crates/smelt-transpiler/tests/": ("smelt-parity-tests",),
    # The shared cases in proofs/cases, which the tests of these crates' provers answer too.
    "proofs/": ("smelt-hir", "smelt-mir", "smelt-frontend-ts", "smelt-codegen-rust", "smelt-ts-types"),
}


def workspace_graph(metadata: dict[str, Any]) -> tuple[dict[str, Path], dict[str, set[str]]]:
    """Return each member's directory (relative to the workspace root) and the
    members that depend on it (its direct reverse dependencies)."""
    root = Path(metadata["workspace_root"])
    member_ids = set(metadata["workspace_members"])
    members = [package for package in metadata["packages"] if package["id"] in member_ids]
    names: set[str] = {package["name"] for package in members}
    directories: dict[str, Path] = {
        package["name"]: Path(package["manifest_path"]).parent.relative_to(root)
        for package in members
    }
    dependents: dict[str, set[str]] = {name: set() for name in names}
    for package in members:
        for dependency in package["dependencies"]:
            if dependency["name"] in names and dependency["name"] != package["name"]:
                dependents[dependency["name"]].add(package["name"])
    return directories, dependents


def owning_member(path: str, directories: dict[str, Path]) -> str | None:
    """Return the member whose directory contains `path` (the deepest one)."""
    best: tuple[int, str] | None = None
    for name, directory in directories.items():
        prefix = directory.as_posix().rstrip("/") + "/"
        if path.startswith(prefix) and (best is None or len(prefix) > best[0]):
            best = (len(prefix), name)
    return best[1] if best else None


def matches(path: str, entry: str) -> bool:
    """Whether `path` is the file `entry` or lies under the directory `entry/`."""
    return path.startswith(entry) if entry.endswith("/") else path == entry


def select(
    changed: list[str], directories: dict[str, Path], dependents: dict[str, set[str]],
) -> tuple[str, list[str], list[str]]:
    """Return (mode, packages, reasons) for the changed files."""
    seeds: set[str] = set()
    reasons: list[str] = []
    for path in changed:
        member = owning_member(path, directories)
        readers = {name for entry, names in PATH_RULES.items() if matches(path, entry) for name in names}
        if member is not None:
            readers.add(member)
        if readers:
            seeds.update(readers)
            continue
        if any(matches(path, entry) for entry in IGNORED):
            continue
        reasons.append(f"{path} is outside every workspace member")
    if reasons:
        return "all", sorted(directories), reasons
    selected = set(seeds)
    pending = list(seeds)
    while pending:
        for dependent in dependents[pending.pop()]:
            if dependent not in selected:
                selected.add(dependent)
                pending.append(dependent)
    return ("some" if selected else "none"), sorted(selected), reasons


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("changed", help="file with one changed path per line, or - for stdin")
    parser.add_argument("--metadata", help="`cargo metadata --no-deps` JSON (default: run cargo)")
    options = parser.parse_args()

    text = sys.stdin.read() if options.changed == "-" else Path(options.changed).read_text()
    changed = [line.strip() for line in text.splitlines() if line.strip()]
    if options.metadata:
        metadata = json.loads(Path(options.metadata).read_text())
    else:
        metadata = json.loads(
            subprocess.run(
                ["cargo", "metadata", "--format-version", "1", "--no-deps"],
                check=True,
                capture_output=True,
                text=True,
            ).stdout
        )

    directories, dependents = workspace_graph(metadata)
    mode, packages, reasons = select(changed, directories, dependents)
    args = "--workspace" if mode == "all" else " ".join(f"-p {name}" for name in packages)

    print(f"{len(changed)} changed file(s); mode={mode}", file=sys.stderr)
    for reason in reasons[:20]:
        print(f"  whole workspace: {reason}", file=sys.stderr)
    if mode == "some":
        print(f"  packages: {', '.join(packages)}", file=sys.stderr)
    print(f"mode={mode}")
    print(f"args={args}")
    if output := os.environ.get("GITHUB_OUTPUT"):
        with open(output, "a", encoding="utf-8") as handle:
            handle.write(f"mode={mode}\nargs={args}\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
