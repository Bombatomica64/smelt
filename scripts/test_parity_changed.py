"""`scripts/parity.sh changed` in parts: what a run with too little time leaves to the next.

The script is the real one, in a small repository. Cargo and the tool that reads records are
stand-ins: each test takes ten seconds by its own word, and a record is the name of a test
that passed on this runtime."""

from __future__ import annotations

import os
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("parity.sh")
RUNTIME = "crates/smelt-runtime/src/runtime/one.rs"
TESTS = [f"t{number:02}" for number in range(40)]

CARGO = r"""#!/bin/bash
case " $* " in
  *" --list "*) printf '%s: test\n' $TESTS ;;
  *" --exact "*)
    while [ "$1" != --exact ]; do shift; done; shift
    echo "$*" >>"$RUNS"
    status=0 ran=0
    for test in "$@"; do
      if [ "$test" = "$HANGS" ]; then exit 124; fi
      ran=$((ran + 1))
      if grep -q "breaks $test\$" "$RUNTIME"; then status=101; echo "test $test ... FAILED"
      else echo "test $test ... ok"; fi
    done
    if [ "$HANGS" = end ]; then exit 124; fi
    echo "test result: done. $ran; finished in $((ran * 10)).00s"
    exit $status ;;
esac
"""

# `t39` leaves no record, as a test that builds no program. An edit concerns `t30` and the
# next ones by what they quote alone, so their records hold after it.
TOOL = r"""#!/bin/bash
verb=$1; shift
case $verb in
  pick) if cmp -s "$2/$RUNTIME" "$3/$RUNTIME"; then known=$1; else known=/dev/null; fi
    grep -vxFf "$known" | sed 's/$/\twhy/' ;;
  holders) : >"$2" ;;
  renew) cat; cmp -s "$4/$RUNTIME" "$5/$RUNTIME" && others=t || others=t3
    grep -vxFf "$3" "$1" | grep "^$others" ;;
esac | grep -vx t39
exit 0
"""


class InParts(unittest.TestCase):
    def setUp(self) -> None:
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.runs = self.root / "target/runs"
        for name, text in {
            "scripts/parity.sh": SCRIPT.read_text(),
            "scripts/check_runtime_needs.py": "",
            RUNTIME: "// first\n",
            "crates/smelt-transpiler/tests/a.rs": "",
            ".gitignore": "target\n",
            "target/cargo": CARGO,
            "target/debug/smelt": "",
            "target/debug/runtime-edit": TOOL,
            "target/runtime-needs/left": "",
        }.items():
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text)
            path.chmod(0o755)
        self.git("init", "-q")
        self.git("add", "-A")
        # What a check of the first runtime left: every test passed.
        kept = self.root / "target/parity"
        kept.mkdir()
        (kept / "checked.tree").write_text(self.git("write-tree"))
        (kept / "checked.records").write_text("\n".join(TESTS) + "\n")
        self.edit("// second\n")

    def git(self, *words: str) -> str:
        return subprocess.run(["git", *words], cwd=self.root, check=True, capture_output=True, text=True).stdout

    def edit(self, text: str) -> None:
        (self.root / RUNTIME).write_text(text)

    def run_once(self, *words: str, hangs: str = "") -> tuple[int, list[str], str]:
        """The exit status, the tests it ran and what it printed."""
        self.runs.write_text("")
        env = {**os.environ, "TESTS": " ".join(TESTS), "RUNS": str(self.runs), "RUNTIME": RUNTIME,
               "HANGS": hangs, "SMELT_PARITY_SECONDS": "200", "SMELT_BIN": "target/debug/smelt",
               "SMELT_CARGO": str(self.root / "target/cargo"), "SMELT_PARITY_MANIFEST_READ": "none"}
        env.pop("CARGO_TARGET_DIR", None)
        env.pop("SMELT_PARITY_SAMPLE", None)
        done = subprocess.run(["scripts/parity.sh", "changed", *words], cwd=self.root, env=env,
                              check=False, capture_output=True, text=True)
        return done.returncode, self.runs.read_text().split(), done.stdout + done.stderr

    def test_the_next_runs_go_on_until_all_passed(self) -> None:
        ran: list[str] = []
        for left in (20, 0):
            status, tests, text = self.run_once()
            ran += tests
            self.assertEqual(status, 3 if left else 0, text)
            self.assertIn(f"NOT A FULL PASS: {left} tests" if left else "a full pass", text)
        self.assertEqual(sorted(ran), TESTS)
        self.assertEqual(self.run_once()[:2], (0, []))

    def test_an_edit_in_between_forgets_what_passed(self) -> None:
        self.run_once()
        self.edit("// third, breaks t00\n")
        status, tests, text = self.run_once()
        self.assertEqual((status, tests), (101, TESTS[:8]), text)
        self.assertIn("stopped: 32 more tests not run", text)
        self.edit("// fourth\n")
        self.assertEqual(self.run_once("--all")[:2], (0, TESTS))

    def test_a_test_that_is_stopped_is_left_for_the_next_run(self) -> None:
        status, _, text = self.run_once(hangs="t10")
        self.assertEqual(status, 3, text)
        self.assertIn("NOT A FULL PASS: 30 tests", text)
        self.assertEqual(self.run_once()[1][0], "t10")

    def test_a_batch_stopped_after_its_last_test_counts_whole(self) -> None:
        status, tests, text = self.run_once(hangs="end")
        self.assertEqual((status, tests), (3, TESTS[:8]), text)
        self.assertIn("NOT A FULL PASS: 32 tests", text)
        self.assertEqual(self.run_once()[1][0], TESTS[8])


if __name__ == "__main__":
    unittest.main()
