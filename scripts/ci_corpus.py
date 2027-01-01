#!/usr/bin/env python3
"""Generate the library corpora, and tell a pull request whether it changes them.

Every library regression job of .github/workflows/ci.yml and the `corpus-gen`
matrix prepare and transpile a library through this one table, so the
generation the byte-identity check compares is exactly the generation the
regression jobs compile and run. The daily library probes prepare their clones
here too (scripts/checkout_probe_libraries.py).

    ci_corpus.py libraries               the corpus libraries, as a JSON list
    ci_corpus.py prepare <lib>           edit the disposable clone; install npm deps
    ci_corpus.py needs-deps <lib>        `true` when the library installs npm deps
    ci_corpus.py generate <lib>          transpile it to target/compat-repos/<lib>/dist-smelt
    ci_corpus.py diff <lib> --out F      compare that output with main's (JSON result)
    ci_corpus.py report <dir> ...        summarise the results; fail an unchecked change

`diff` downloads the `corpus-gen-<lib>` artifact a ci.yml run on main uploaded
for the nearest first-parent ancestor of the pull request's base that main's CI
ran on. Commits CI never ran on (documentation-only pushes, `paths-ignore`)
cannot change generation, so they are walked past. A nearer run that has no
artifact (still running, or failed before generating) means the comparison
cannot be made yet: the result is `skipped` with the reason, never a failure.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import tempfile
from collections.abc import Callable
from pathlib import Path

from corpus_config import LIBRARIES, REPOS, SMELT

#: Generated paths that are not smelt's output: cargo writes them when a job
#: compiles the crate.
NOT_GENERATED = ("target/", "Cargo.lock")

#: How many first-parent commits `diff` walks back looking for main's output.
ANCESTOR_LIMIT = 100

#: How many changed files the report lists per corpus.
LISTED_FILES = 40

#: Hidden marker of the pull request comment `report` keeps up to date.
COMMENT_MARKER = "<!-- smelt-corpus-identity -->"

#: The label that asks for a FULL run (.github/workflows/regressions-label.yml).
FULL_LABEL = "run-regressions"

#: Radash declares its Jest-style globals ambiently; the explicit import keeps
#: `typed.test.ts` discoverable without changing any other upstream source.
RADASH_TYPED_TEST = "src/tests/typed.test.ts"
RADASH_IMPORT = "import { describe, test } from 'vitest'"

#: date-fns specs importing the sibling `@date-fns/tz` / `@date-fns/utc`
#: packages (JavaScript behind hand-written `.d.ts`), which the clone drops.
DATE_FNS_TZ_SPECS = 194


def clone(library: str) -> Path:
    """The disposable clone of `library`."""
    return REPOS / library


def prepare(library: str, root: Path | None = None) -> None:
    """Make the clone (at `root` when given) ready to transpile: library-specific
    edits, npm deps."""
    root = root or clone(library)
    if library == "radash":
        path = root / RADASH_TYPED_TEST
        lines = path.read_text(encoding="utf-8").splitlines(keepends=True)
        anchor = next(i for i, line in enumerate(lines) if "import { assert } from 'chai'" in line)
        lines.insert(anchor + 1, RADASH_IMPORT + "\n")
        path.write_text("".join(lines), encoding="utf-8")
        if "".join(lines).count(RADASH_IMPORT) != 1:
            raise SystemExit(f"{path}: expected exactly one `{RADASH_IMPORT}`")
    if library == "date-fns":
        specs = [path for path in sorted((root / "pkgs/core/src").rglob("test.ts"))
                 if "@date-fns/tz" in (text := path.read_text(encoding="utf-8"))
                 or "@date-fns/utc" in text]
        if len(specs) != DATE_FNS_TZ_SPECS:
            raise SystemExit(f"date-fns: {len(specs)} specs import @date-fns/tz|utc, "
                             f"expected {DATE_FNS_TZ_SPECS}; recount after a pin bump")
        for path in specs:
            path.unlink()
    if LIBRARIES[library]["deps"] and not (root / "node_modules").is_dir():
        # The lockfile's dependencies let the checker see what the library's
        # own `tsc` sees (remeda's types import `type-fest`).
        subprocess.run(["npm", "ci", "--ignore-scripts", "--no-audit", "--no-fund"],
                       cwd=root, check=True)


def generate(library: str) -> None:
    """Transpile `library` with the build job's smelt."""
    command = [SMELT, "--manifest-path", str(clone(library) / "Smelt.toml"),
               *LIBRARIES[library]["smelt"]]
    print("+ " + " ".join(command), flush=True)
    subprocess.run(command, check=True)


def generated_files(root: Path) -> dict[str, bytes]:
    """Every file smelt generated under `root`, by relative path."""
    files = {}
    if not root.is_dir():
        return files
    for path in sorted(root.rglob("*")):
        relative = path.relative_to(root).as_posix()
        if path.is_file() and not any(
                relative == entry or relative.startswith(entry) for entry in NOT_GENERATED):
            files[relative] = path.read_bytes()
    return files


def compare(base: dict[str, bytes], new: dict[str, bytes]) -> dict[str, list[str]]:
    """The files `new` adds, removes and changes relative to `base`."""
    return {
        "added": sorted(set(new) - set(base)),
        "removed": sorted(set(base) - set(new)),
        "changed": sorted(path for path in set(base) & set(new) if base[path] != new[path]),
    }


def select_base(
    ancestors: list[str], runs_of: Callable[[str], list[str]], artifacts: dict[str, int],
) -> tuple[str | None, int | None, str]:
    """Choose main's output to compare with: (commit, run id, reason).

    `ancestors` is the first-parent history from the base, newest first;
    `runs_of(commit)` lists the statuses of main's ci.yml runs on a commit;
    `artifacts` maps a commit to the run holding its corpus artifact. Walks
    past commits no run saw (they cannot change generation) and stops at the
    first one a run saw: its artifact, or no comparison yet.
    """
    for commit in ancestors:
        if commit in artifacts:
            return commit, artifacts[commit], f"main's output at {commit[:12]}"
        statuses = runs_of(commit)
        if statuses:
            return None, None, (f"main's CI run on {commit[:12]} ({', '.join(sorted(set(statuses)))}) "
                                "has no corpus output yet; nothing to compare with")
    return None, None, (f"no main CI run in the last {len(ancestors)} commits uploaded corpus "
                        "output (the first runs after this check landed)")


def gh_json(path: str) -> list | dict:
    """GET a GitHub API path (paginated) through the `gh` CLI."""
    output = subprocess.run(["gh", "api", "--paginate", "--slurp", path],
                            check=True, capture_output=True, text=True).stdout
    return json.loads(output)


def main_runs(commit: str) -> list[str]:
    """The statuses of main's ci.yml runs on `commit`."""
    repo = os.environ["GITHUB_REPOSITORY"]
    page = gh_json(f"repos/{repo}/actions/workflows/ci.yml/runs?branch=main&head_sha={commit}")
    return [run["conclusion"] or run["status"] for part in page for run in part["workflow_runs"]]


def main_artifacts(library: str) -> dict[str, int]:
    """Main's live `corpus-gen-<library>` artifacts: the run holding each, by commit."""
    repo = os.environ["GITHUB_REPOSITORY"]
    artifacts: dict[str, int] = {}
    pages = gh_json(f"repos/{repo}/actions/artifacts?name=corpus-gen-{library}&per_page=100")
    for artifact in (artifact for page in pages for artifact in page["artifacts"]):
        source = artifact.get("workflow_run") or {}
        if not artifact["expired"] and source.get("head_branch") == "main":
            artifacts.setdefault(source["head_sha"], source["id"])
    return artifacts


def first_parent_history(base: str) -> list[str]:
    """`base` and its first-parent ancestors, newest first."""
    return subprocess.run(
        ["git", "rev-list", "--first-parent", f"--max-count={ANCESTOR_LIMIT}", base],
        check=True, capture_output=True, text=True).stdout.split()


def diff(library: str, base_commit: str) -> dict:
    """Compare this run's generation of `library` with main's."""
    result = {"library": library, "base": base_commit}
    commit, run_id, reason = select_base(first_parent_history(base_commit), main_runs,
                                         main_artifacts(library))
    result["reason"] = reason
    if commit is None:
        result["status"] = "skipped"
        return result
    with tempfile.TemporaryDirectory() as scratch:
        subprocess.run(["gh", "run", "download", str(run_id), "--repo", os.environ["GITHUB_REPOSITORY"],
                        "--name", f"corpus-gen-{library}", "--dir", scratch], check=True)
        changes = compare(generated_files(Path(scratch)),
                          generated_files(clone(library) / "dist-smelt"))
    result.update(changes, compared_with=commit,
                  status="differs" if any(changes.values()) else "identical")
    return result


def full_run(number: str, head: str) -> tuple[str | None, str]:
    """The green FULL run that checked `head` for a labelled pull request.

    For a QUICK run, whose event may be older than the label: a rerun replays
    the event, so the labels are asked for now. The label alone proves nothing;
    the run it started (a `workflow_dispatch` of ci.yml, always FULL) has to be
    green on this very commit. Returns that run's URL, or None and the reason;
    a question without an answer is a reason like any other.
    """
    repo = os.environ["GITHUB_REPOSITORY"]
    add = ("add it (`gh pr edit <n> --add-label run-regressions`) so the corpus "
           "compile-and-run jobs check the change")
    if not number or not head:
        return None, f"no pull request is known to carry the `{FULL_LABEL}` label"
    try:
        labels = {label["name"] for page in gh_json(f"repos/{repo}/pulls/{number}")
                  for label in page["labels"]}
        if FULL_LABEL not in labels:
            return None, f"this pull request lacks the `{FULL_LABEL}` label: {add}"
        runs = [run for page in gh_json(f"repos/{repo}/actions/workflows/ci.yml/runs"
                                        f"?event=workflow_dispatch&head_sha={head}&per_page=100")
                for run in page["workflow_runs"]]
    except (subprocess.CalledProcessError, OSError, ValueError, KeyError, TypeError) as error:
        detail = str(getattr(error, "stderr", None) or error).strip()
        return None, (f"GitHub did not say whether the `{FULL_LABEL}` label is set and its full run "
                      f"is green ({detail}): rerun this job")
    green = next((run["html_url"] for run in runs if run["conclusion"] == "success"), None)
    if green:
        return green, ""
    seen = ", ".join(f"{run['html_url']} ({run['conclusion'] or run['status']})" for run in runs)
    return None, (f"the `{FULL_LABEL}` label is set, but no full run is green on {head}: "
                  + (f"{seen}; rerun this job when one is" if seen else
                     "start one (`gh workflow run ci.yml --ref <branch>`), then rerun this job"))


def render(results: list[dict], expected: list[str], checked_by: str | None,
           unchecked: str = "") -> tuple[str, list[str]]:
    """The report's markdown, and the reasons it fails (empty: it passes).

    `checked_by` names the run whose corpus jobs compile and run the change;
    without one, `unchecked` says why, and a difference fails.
    """
    by_library = {result["library"]: result for result in results}
    lines = [COMMENT_MARKER, "## Corpus generation vs main", "",
             "| Corpus | Generated output | Detail |", "| --- | --- | --- |"]
    failures = []
    for library in expected:
        result = by_library.get(library)
        if result is None:
            lines.append(f"| {library} | **not generated** | the corpus-gen job failed; see its log |")
            failures.append(f"{library}: generation failed (no result)")
            continue
        status = result["status"]
        if status == "differs":
            counts = ", ".join(f"{len(result[kind])} {kind}" for kind in ("changed", "added", "removed")
                               if result[kind])
            lines.append(f"| {library} | **differs** | {counts} vs {result['reason']} |")
        else:
            lines.append(f"| {library} | {status} | {result['reason']} |")
    for library in expected:
        result = by_library.get(library)
        if not result or result["status"] != "differs":
            continue
        lines += ["", f"<details><summary>{library}: files that differ</summary>", ""]
        listed = [(kind, path) for kind in ("changed", "added", "removed") for path in result[kind]]
        lines += [f"- {kind}: `{path}`" for kind, path in listed[:LISTED_FILES]]
        if len(listed) > LISTED_FILES:
            lines.append(f"- ... and {len(listed) - LISTED_FILES} more")
        lines += ["", "</details>"]
    differing = [library for library in expected
                 if by_library.get(library, {}).get("status") == "differs"]
    if differing and not checked_by:
        failures.append(f"generated output of {', '.join(differing)} differs from main, and {unchecked}")
    if differing and checked_by:
        lines += ["", f"The corpus jobs compile and run the change in {checked_by}."]
    return "\n".join(lines) + "\n", failures


def upsert_comment(body: str, has_changes: bool) -> None:
    """Keep one report comment on the pull request; create it only for a change.

    Best effort: a fork's read-only token cannot comment, and the job summary
    and the check's own verdict carry the same report.
    """
    repo, number = os.environ["GITHUB_REPOSITORY"], os.environ.get("PR_NUMBER", "")
    if not number:
        return
    try:
        pages = gh_json(f"repos/{repo}/issues/{number}/comments?per_page=100")
        existing = next((comment["id"] for page in pages for comment in page
                         if COMMENT_MARKER in comment["body"]), None)
        if existing is not None:
            subprocess.run(["gh", "api", "-X", "PATCH", f"repos/{repo}/issues/comments/{existing}",
                            "-f", f"body={body}"], check=True, capture_output=True)
        elif has_changes:
            subprocess.run(["gh", "api", f"repos/{repo}/issues/{number}/comments",
                            "-f", f"body={body}"], check=True, capture_output=True)
    except subprocess.CalledProcessError as error:
        print(f"::warning::could not update the pull request comment: {error.stderr!r}")


def report(directory: Path, full: bool, comment: bool, skip: str | None) -> int:
    """Summarise every `*.json` result in `directory`; return the exit status.

    `full` says that this run has the corpus compile-and-run jobs itself; a
    QUICK run with a difference needs a green full run on the same head.
    `skip` names why no corpus was generated in a run that cannot change one
    (the change does not rebuild smelt); every library is then reported as
    skipped for that reason.
    """
    if skip:
        results = [{"library": library, "status": "skipped", "reason": skip} for library in LIBRARIES]
    else:
        results = [json.loads(path.read_text(encoding="utf-8"))
                   for path in sorted(directory.glob("*.json"))]
    differs = any(result.get("status") == "differs" for result in results)
    checked_by, unchecked = ("this run", "") if full else (None, "")
    if differs and not full:
        checked_by, unchecked = full_run(os.environ.get("PR_NUMBER", ""), os.environ.get("HEAD_SHA", ""))
    body, failures = render(results, list(LIBRARIES), checked_by, unchecked)
    print(body)
    summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary:
        with open(summary, "a", encoding="utf-8") as handle:
            handle.write(body)
    if comment:
        upsert_comment(body, differs)
    for failure in failures:
        print(f"::error::{failure}")
    return 1 if failures else 0


def main(argv: list[str]) -> int:
    """CLI entry point; returns the process exit status."""
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("libraries")
    for name in ("prepare", "needs-deps", "generate"):
        commands.add_parser(name).add_argument("library", choices=LIBRARIES)
    diffing = commands.add_parser("diff")
    diffing.add_argument("library", choices=LIBRARIES)
    diffing.add_argument("--base", required=True, help="the commit the change applies to")
    diffing.add_argument("--out", required=True, type=Path)
    reporting = commands.add_parser("report")
    reporting.add_argument("results", type=Path)
    reporting.add_argument("--full", choices=("true", "false"), required=True,
                           help="whether this run has the corpus compile-and-run jobs")
    reporting.add_argument("--comment", action="store_true", help="update the pull request comment")
    reporting.add_argument("--skip", help="no corpus was generated, for this reason")
    options = parser.parse_args(argv)
    if options.command == "libraries":
        print(json.dumps(list(LIBRARIES)))
    elif options.command == "prepare":
        prepare(options.library)
    elif options.command == "needs-deps":
        print("true" if LIBRARIES[options.library]["deps"] else "false")
    elif options.command == "generate":
        generate(options.library)
    elif options.command == "diff":
        result = diff(options.library, options.base)
        options.out.write_text(json.dumps(result, indent=1), encoding="utf-8")
        print(f"{options.library}: {result['status']} ({result['reason']})")
    elif options.command == "report":
        return report(options.results, options.full == "true", options.comment, options.skip)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
