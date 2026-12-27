#!/usr/bin/env python3
"""Unit tests for the erasure ranking. Run: python3 -m unittest discover -s scripts"""

import contextlib
import io
import json
import os
import stat
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import erasure_ranking as ranking


def origin(reason, rule, uses, **more):
    """An origin of a trace."""
    return {"input": "lib", "file": "src/a.ts", "line": 3, "column": 1, "owner": "f", "subject": "T",
            "stage": "lift-gate", "reason": reason, "rule": rule, "class": "avoidable", "uses": uses} | more


def use(number, section="library", kind="value", **more):
    """A use of the origin at position `number`."""
    return {"section": section, "kind": kind, "origin": number} | more


RETURN_ONLY = "return-only: no argument fixes it"
BOUNDED = "bounded parameter: no trait"

#: A library whose tests repeat one loss, whose own code has another.
TRACE = {
    "version": 1,
    "inputs": {"lib": {"intake": {}}},
    "origins": [
        origin("erased-generic", RETURN_ONLY, {"test": {"value": 5}, "library": {"value": 1}}),
        origin("erased-generic", BOUNDED, {"library": {"value": 2, "call": 1, "write": 7}}, line=9),
        origin("unknown-source", "an annotation", {"library": {"read": 4}}, **{"class": "legitimate"}),
        origin("explicit-any", "an annotation", {"library": {"read": 2}}),
    ],
    "uses": [
        *[use(0, "test") for _ in range(5)], use(0, also=1),
        use(1, also=0), use(1), use(1, kind="call"), use(1, kind="write", also=0),
    ],
}

FIXED = "A type parameter only the result or the destination fixes"
TRAITS = "Bounded type parameters without a trait for the bound"


class Causes(unittest.TestCase):
    def test_a_rule_names_its_cause_and_owner(self):
        self.assertEqual(ranking.cause_of(origin("erased-generic", RETURN_ONLY, {})), (FIXED, "#710"))
        self.assertEqual(ranking.cause_of(origin("erased-generic", BOUNDED, {})), (TRAITS, "#714"))

    def test_a_class_is_told_from_a_type_level_utility(self):
        rule = "a class nothing declares"
        self.assertEqual(ranking.cause_of(origin("unresolved-class", rule, {}, subject="Headers"))[1], "#716")
        self.assertEqual(ranking.cause_of(origin("unresolved-class", rule, {}, subject="Partial<T>"))[1], "#717")

    def test_a_rule_nothing_maps_is_shown_under_its_own_name(self):
        self.assertEqual(ranking.cause_of(origin("new-reason", "a new rule", {})), ("new-reason: a new rule", "-"))


class Rank(unittest.TestCase):
    def test_only_counted_avoidable_uses_are_ranked(self):
        run = ranking.Ranking({"lib": TRACE})
        self.assertEqual(run.totals["lib"], {"avoidable": 9, "boundary": 4, "any": 2})
        self.assertEqual((run.total(FIXED), run.total(TRAITS)), (6, 3))

    def test_library_code_has_an_order_of_its_own(self):
        run = ranking.Ranking({"lib": TRACE})
        self.assertEqual(run.by_total(), [FIXED, TRAITS])
        self.assertEqual(run.by_library_code(), [TRAITS, FIXED])

    def test_a_second_loss_is_counted_by_use(self):
        # The write has a second loss too, and is in no total.
        self.assertEqual(ranking.second_losses(TRACE), {0: (1, 1), 1: (1, 1)})
        text = ranking.render(ranking.Ranking({"lib": TRACE}))
        self.assertIn(f"| 1 | {TRAITS} | #714 | 3 | 75.0% | 33.3% |", text)
        self.assertIn("- 3 uses, 1 with another loss: lib `src/a.ts:9` T", text)

    def test_an_input_that_stopped_is_named(self):
        stopped = TRACE | {"inputs": {"lib": {"intake": {"stopped": {"stage": "lower", "message": "no\nmore"}}}}}
        self.assertIn("**lib stopped at `lower`**: no\n", ranking.render(ranking.Ranking({"lib": stopped})))

    def test_two_runs_are_compared_over_the_libraries_both_have(self):
        fewer = TRACE | {"origins": TRACE["origins"][1:], "uses": []}
        before = ranking.Ranking({"lib": TRACE, "gone": TRACE})
        text = ranking.render_changes(before, ranking.Ranking({"lib": fewer}))
        self.assertIn("Only one of the runs has gone", text)
        self.assertIn("| lib | 9 | 3 | -6 |", text)
        self.assertIn(f"| {FIXED} | #710 | 6 | 0 | -6 |", text)
        self.assertNotIn(TRAITS, text)


class Command(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        (self.root / "repos" / "remeda").mkdir(parents=True)

    def smelt(self, body):
        """A stand-in for the compiler."""
        path = self.root / "smelt"
        path.write_text(f"#!{sys.executable}\nimport sys, pathlib, json\n{body}\n")
        path.chmod(path.stat().st_mode | stat.S_IXUSR)
        return path

    def run_main(self, *arguments):
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
            return ranking.main([*arguments, "--out", str(self.root / "out"), "--repos", str(self.root / "repos"),
                                 "remeda"])

    def test_it_traces_with_this_checkouts_manifest_and_leaves_the_clone_as_it_was(self):
        binary = self.smelt(
            "assert pathlib.Path(sys.argv[2]).read_bytes() == pathlib.Path("
            f"{str(ranking.MANIFESTS / 'remeda' / 'Smelt.toml')!r}).read_bytes()\n"
            "assert '--erasure-origins' in sys.argv\n"
            f"pathlib.Path(sys.argv[sys.argv.index('--output') + 1]).write_text(json.dumps({TRACE!r}))")
        self.assertEqual(self.run_main("--smelt", str(binary)), 0)
        self.assertEqual(list((self.root / "repos" / "remeda").iterdir()), [])
        self.assertIn(TRAITS, (self.root / "out" / "ranking.md").read_text())

    def test_a_failing_compiler_fails_the_command_and_leaves_the_clone_as_it_was(self):
        with self.assertRaises(ranking.subprocess.CalledProcessError):
            self.run_main("--smelt", str(self.smelt("sys.exit(3)")))
        self.assertEqual(list((self.root / "repos" / "remeda").iterdir()), [])

    def test_ranking_without_a_trace_is_an_error(self):
        with self.assertRaises(SystemExit):
            self.run_main("--no-trace")

    def test_kept_traces_are_ranked_without_the_compiler(self):
        (self.root / "out").mkdir()
        (self.root / "out" / "remeda.json").write_text(json.dumps(TRACE))
        self.assertEqual(self.run_main("--no-trace"), 0)


if __name__ == "__main__":
    unittest.main()
