"""Regression tests for three-way parity, including failed non-winning repeats."""
import unittest

from results_check import problems
from run import keep_best


def result(checksum=42, ns=100):
    return dict(kind="result", case="example", checksum=checksum, iterations=10,
                samples=5, ops_per_sec=1e9 / ns, ns_per_op_median=ns)


class BenchmarkParity(unittest.TestCase):
    def setUp(self):
        self.row = dict(lib="library", case="example", has_ts=True)
        for side in ("ts", "bun", "rust"):
            keep_best(self.row, side, result())
        self.run_data = {"meta": {"bun": "1.4.5"}, "rows": [self.row]}

    def test_valid(self):
        keep_best(self.row, "bun", dict(result(ns=50), cpu_ns_per_op=75))
        self.assertEqual(self.row["bun_cpu_ns_observations"], [None, 75])
        self.assertEqual(self.row["bun"]["ns_per_op_median"], 50)
        self.assertEqual(len(self.row["bun_observations"]), 2)
        self.assertEqual(problems(self.run_data), [])

    def test_legacy_and_typed_rows(self):
        del self.row["bun"]
        self.assertTrue(problems(self.run_data))
        self.assertEqual(problems({"meta": {}, "rows": [self.row]}), [])
        del self.row["ts"]
        self.row["has_ts"] = False
        self.assertEqual(problems(self.run_data), [])

    def test_wrong_bun_answer(self):
        self.row["bun"] = result(checksum=0)
        self.assertTrue(problems(self.run_data))

    def test_slower_repeat_cannot_hide_a_mismatch(self):
        keep_best(self.row, "rust", result(checksum=0, ns=200))
        self.assertTrue(problems(self.run_data))

    def test_failed_or_wrong_case_repeat_invalidates_row(self):
        for bad in [{"error": "failed"}, dict(result(), case="other"), dict(result(), iterations=0),
                    dict(result(), samples=None), dict(result(), ops_per_sec=float("inf"))]:
            with self.subTest(bad=bad):
                row = self.row.copy()
                keep_best(row, "bun", bad)
                self.assertIn("bun_error", row)
