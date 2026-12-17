#!/usr/bin/env python3
"""Unit tests for the library probe script. Run: python3 -m unittest discover -s scripts"""

import contextlib
import io
import json
import os
import stat
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import checkout_probe_libraries
import probe_libraries

LIBRARY = {"name": "lib", "repo": "owner/lib", "ref": "0123456789abcdef", "lang": "ts",
           "roots": ["src"]}

#: What `smelt probe --format json` writes for a library that does not
#: transpile, cut from its report on neverthrow; `LIB` stands for the checkout.
BLOCKED = {
    "project": "lib",
    "transpiled": False,
    "abort_file": "LIB/src/result.ts",
    "files_scanned": 8,
    "files_with_blockers": 3,
    "category_counts": {"unresolved-reference": 1, "unsupported-lowering": 4},
    "blockers": [
        {"category": "unsupported-lowering", "code": "smelt::unsupported-ts",
         "shape": "implemented interface method `X` has a mismatched signature",
         "occurrences": 4, "files": 2, "example_file": "LIB/src/result.ts"},
        {"category": "unresolved-reference", "code": "smelt::unsupported-ts",
         "shape": "unresolved identifier `X`",
         "occurrences": 1, "files": 1, "example_file": "LIB/src/result.ts"},
    ],
}

TRANSPILED = {"project": "lib", "transpiled": True, "files_scanned": 8,
              "files_with_blockers": 0, "category_counts": {}, "blockers": []}

#: A stand-in `smelt`: writes the JSON prepared for its subcommand, or fails
#: like the type gate does when there is none.
FAKE_SMELT = """#!{python}
import json, pathlib, sys
here = pathlib.Path(__file__).parent
with open(here / "calls", "a") as calls:
    calls.write(json.dumps(sys.argv[1:]) + "\\n")
answer = here / (sys.argv[1] + ".json")
if not answer.exists():
    sys.exit("Error: the type checkers reported 1 error(s)")
pathlib.Path(sys.argv[sys.argv.index("--output") + 1]).write_text(answer.read_text())
"""


class Probe(unittest.TestCase):
    """`probe_libraries.py` against a stand-in `smelt`."""

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.dir = Path(directory.name)
        self.smelt = self.dir / "smelt"
        self.smelt.write_text(FAKE_SMELT.replace("{python}", sys.executable))
        self.smelt.chmod(self.smelt.stat().st_mode | stat.S_IXUSR)
        (self.dir / "fixtures/lib").mkdir(parents=True)
        (self.dir / "fixtures/lib/Smelt.toml").write_text(
            '[output]\ntarget = "./dist-smelt"\n[build]\n')
        self.checkout = self.dir / "work/lib"
        self.checkout.mkdir(parents=True)
        self.config = self.dir / "libraries.json"
        self.config.write_text(json.dumps({"libraries": [LIBRARY]}))
        self.report = self.dir / "report.md"
        self.report.write_text("previous report")

    def answer(self, command, document):
        """Make the stand-in's `command` write `document`."""
        text = json.dumps(document).replace("LIB/", f"{self.checkout}/")
        (self.dir / f"{command}.json").write_text(text)

    def run_main(self):
        """Run the script; return its exit status, stderr and the report."""
        argv = ["probe_libraries.py", "--config", str(self.config),
                "--fixtures", str(self.dir / "fixtures"), "--work-dir", str(self.dir / "work"),
                "--output", str(self.report), "--smelt-bin", str(self.smelt),
                "--smelt-root", str(self.dir), "--date", "2026-01-02"]
        errors = io.StringIO()
        with mock.patch.object(sys, "argv", argv), contextlib.redirect_stderr(errors):
            status = probe_libraries.main()
        return status, errors.getvalue(), self.report.read_text()

    def assert_refused(self, reason):
        """The run fails for `reason` and leaves the previous report alone."""
        status, errors, report = self.run_main()
        self.assertEqual(status, 1)
        self.assertIn(reason, errors)
        self.assertEqual(report, "previous report")

    def test_reports_the_abort_file_and_the_blocker_classes(self):
        self.answer("probe", BLOCKED)
        status, _, report = self.run_main()
        self.assertEqual(status, 0)
        self.assertIn("| [lib](https://github.com/owner/lib) | TS | **no** | n/a "
                      "| `src/result.ts` | 2 | unsupported-lowering 4, unresolved-reference 1 |",
                      report)
        self.assertIn("- Source files: 8 · with blockers: 3", report)
        self.assertIn("| 4 | 2 | unsupported-lowering "
                      "| implemented interface method `X` has a mismatched signature |", report)

    def test_counts_the_generated_tests_without_rebuilding(self):
        self.answer("probe", TRANSPILED)
        self.answer("rust-test-report", {"full": {"run": {
            "counts": {"passed": 381, "failed": 6}, "summary": "381 passed; 6 failed",
            "excerpt": []}}})
        status, _, report = self.run_main()
        self.assertEqual(status, 0)
        self.assertIn("| TS | **yes** | 381 / 6 |", report)
        calls = [json.loads(line) for line in (self.dir / "calls").read_text().splitlines()]
        suite = next(call for call in calls if call[0] == "rust-test-report")
        # The rebuild it asks for applies the type gate, which refused the
        # libraries the probe had just lowered: their counts went missing.
        self.assertNotIn("--build-manifest", suite)
        self.assertIn(str(self.checkout / "dist-smelt/Cargo.toml"), suite)

    def test_names_why_an_emitted_suite_did_not_run(self):
        self.answer("probe", TRANSPILED)
        self.answer("rust-test-report", {"full": {"run": {
            "counts": None, "summary": None,
            "excerpt": ["warning: unused", "error[E0308]: mismatched types"]}}})
        status, _, report = self.run_main()
        self.assertEqual(status, 0)
        self.assertIn("did not run: error[E0308]: mismatched types", report)

    def test_refuses_a_failure_without_abort_file_or_blockers(self):
        # The report committed daily from 2026-11-16 to 2026-12-17.
        empty = {**BLOCKED, "blockers": [], "category_counts": {}, "files_with_blockers": 0}
        del empty["abort_file"]
        self.answer("probe", empty)
        self.assert_refused("neither the file it aborts at nor any blocker in 8 files")

    def test_either_evidence_is_enough(self):
        only_blockers = {key: value for key, value in BLOCKED.items() if key != "abort_file"}
        only_abort = {**BLOCKED, "blockers": [], "category_counts": {}}
        for document in (only_blockers, only_abort):
            self.answer("probe", document)
            self.assertEqual(self.run_main()[0], 0)

    def test_refuses_a_library_without_sources(self):
        self.answer("probe", {**BLOCKED, "files_scanned": 0})
        self.assert_refused("scanned 0 source files")

    def test_refuses_a_missing_checkout(self):
        self.checkout.rmdir()
        self.assert_refused("1 of 1 libraries were not checked out: lib")

    def test_refuses_a_smelt_that_writes_no_report(self):
        self.assert_refused("`smelt probe` exited with 1 and wrote no report: Error: the type")
        self.answer("probe", TRANSPILED)
        self.assert_refused("`smelt rust-test-report` exited with 1 and wrote no report")

    def test_a_stale_report_is_not_read_again(self):
        (self.checkout / "_probe.json").write_text(json.dumps(BLOCKED))
        self.assert_refused("wrote no report")


class Checkout(unittest.TestCase):
    """`checkout_probe_libraries.py`."""

    def test_a_gated_library_is_prepared_like_its_gate_every_time(self):
        with tempfile.TemporaryDirectory() as directory:
            git = ["git", "-C", directory, "-c", "user.name=t", "-c", "user.email=t@example.com"]
            run = checkout_probe_libraries.subprocess.run
            spec = Path(directory, checkout_probe_libraries.ci_corpus.RADASH_TYPED_TEST)
            spec.parent.mkdir(parents=True)
            spec.write_text("import { assert } from 'chai'\n")
            for command in (["init", "-q"], ["add", "."], ["commit", "-qm", "pin"]):
                run([*git, *command], check=True)
            # The second time the checkout is reused, already edited.
            for _ in range(2):
                checkout_probe_libraries.prepare(directory, {"name": "radash"})
                self.assertEqual(
                    spec.read_text().count(checkout_probe_libraries.ci_corpus.RADASH_IMPORT), 1)
            checkout_probe_libraries.prepare(directory, {"name": "valibot"})
            self.assertEqual(spec.read_text(), "import { assert } from 'chai'\n")


if __name__ == "__main__":
    unittest.main()
