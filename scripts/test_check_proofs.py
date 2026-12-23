#!/usr/bin/env python3
"""Unit tests for check_proofs.py. AnTT itself is not needed: proofs.yml runs it."""

import os
import pathlib
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import check_proofs

INTERVAL = {"name": "a", "op": "add", "left": [0, None], "right": [-1, 2], "result": [-1, None]}



def cycle(**changes):
    """A valid cycle case, with `changes`."""
    return {"name": "a", "components": [["leaf"], ["node"]], "edges": [["node", "leaf", "late"]],
            "type": "node", "answer": "plain", **changes}


CYCLES = [cycle(name=f"case_{answer}", answer=answer) for answer in check_proofs.COLLECTIONS]


def zone(**changes):
    """A valid zone case, with `changes`."""
    return {"name": "a", "facts": [["i", "len", -1]], "query": ["i", "len", -1], "answer": "proved", **changes}


def zones(*first):
    """Zone cases that expect every answer, `first` ahead of the others."""
    return [*first, *(zone(name=f"case_{answer}", answer=answer) for answer in check_proofs.ANSWERS)]


class Render(unittest.TestCase):
    """The shared cases as AnTT text."""

    def test_the_committed_cases_render(self):
        check_proofs.render(check_proofs.load_cases("zones"), check_proofs.load_cases("intervals"),
                            check_proofs.load_cases("cycles"))

    def test_a_case_keeps_its_facts_steps_and_answer(self):
        case = zone(then=[{"assign": ["i", "i", 1]}, {"forget": "j"}, {"guard": [["i", 2], ">=", 5, False]}])
        self.assertEqual(
            check_proofs.render_zone(case),
            "answer 4 [ ([ assume (fact 1 2 (neg_of_nat 1)) ] ++ [ assign 1 1 (of_nat 1) ] ++ [ havoc 3 ] "
            "++ given (guard ge (1, of_nat 2) (0, of_nat 5) false)) ] 1 2 (neg_of_nat 1) ≡ proved")

    def test_zero_is_variable_0(self):
        self.assertIn("fact 0 1 (of_nat 0)", check_proofs.render_zone(zone(facts=[["zero", "i", 0]])))

    def test_an_open_end_is_no_bound(self):
        self.assertTrue(check_proofs.render_interval(INTERVAL).startswith("add (interval (some (of_nat 0)) none)"))

    def test_a_case_outside_the_format_is_refused(self):
        for change in ({"fact": []}, {"answer": "maybe"}, {"query": ["i", "len", 0.5]}, {"query": ["i", "len", True]},
                       {"then": [{"assign": ["i", "i"]}]}, {"then": [{"guard": ["i", "<", "len", 1]}]},
                       {"then": [{"wait": "i"}]}, {"name": "A b"}):
            with self.subTest(change), self.assertRaises(check_proofs.CaseError):
                check_proofs.render(zones(zone(**change)), [INTERVAL], CYCLES)

    def test_a_cycle_case_numbers_types_and_components_in_order(self):
        self.assertEqual(check_proofs.render_cycle(cycle()),
                         "collection [ link 1 0 true ] [ 0, 1 ] 1 ≡ plain")

    def test_a_cycle_case_outside_the_format_is_refused(self):
        for change in ({"answer": "maybe"}, {"edges": [["node", "other", "late"]]}, {"type": "other"},
                       {"edges": [["node", "leaf", "later"]]}, {"components": [["node"], ["node"]]}):
            with self.subTest(change), self.assertRaises(check_proofs.CaseError):
                check_proofs.render(zones(), [INTERVAL], [*CYCLES, cycle(**change)])
        with self.assertRaises(check_proofs.CaseError):
            check_proofs.render(zones(), [INTERVAL], CYCLES[:1])

    def test_a_repeated_name_or_a_missing_kind_of_answer_is_refused(self):
        with self.assertRaises(check_proofs.CaseError):
            check_proofs.render(zones(zone(), zone()), [INTERVAL], CYCLES)
        with self.assertRaises(check_proofs.CaseError):
            check_proofs.render([zone()], [INTERVAL], CYCLES)
        with self.assertRaises(check_proofs.CaseError):
            check_proofs.render(zones(), [], CYCLES)


class Verdict(unittest.TestCase):
    """What the gate makes of AnTT's report."""

    def test_only_a_clean_acceptance_of_every_file_passes(self):
        modules = [{"name": "smelt"}, {"name": "smelt.A"}]
        self.assertEqual(
            check_proofs.report_problems({"verdict": "accepted", "modules": modules}, {"smelt", "smelt.A"}), [])
        for verdict in ("accepted:with-axioms", "accepted:with-holes", "rejected:user"):
            self.assertEqual(len(check_proofs.report_problems({"verdict": verdict, "modules": modules}, {"smelt"})), 1)
        self.assertEqual(
            len(check_proofs.report_problems({"verdict": "accepted", "modules": modules}, {"smelt.B"})), 1)

    def test_the_root_module_is_the_library(self):
        with tempfile.TemporaryDirectory() as folder:
            for name in ("Lib.antt", "A.antt", "A/B.antt"):
                path = pathlib.Path(folder) / name
                path.parent.mkdir(exist_ok=True)
                path.touch()
            self.assertEqual(check_proofs.module_names(pathlib.Path(folder)), {"smelt", "smelt.A", "smelt.A.B"})


if __name__ == "__main__":
    unittest.main()
