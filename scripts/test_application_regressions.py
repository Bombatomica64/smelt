import json
import unittest

from application_regressions import FIXTURES, ROOT, TARGETS, measure
from check_ci_gates import job_blocks


class ApplicationRegressions(unittest.TestCase):
    def test_every_entry_has_a_pin_and_every_public_target_runs(self):
        baselines = json.loads((FIXTURES / "baseline.json").read_text())
        self.assertEqual(set(baselines), set(TARGETS))
        for name, target in TARGETS.items():
            self.assertCountEqual(target["entries"], baselines[name].keys())
            self.assertTrue(target["entries"])
        workflow = (ROOT / ".github/workflows/ci.yml").read_text()
        job = job_blocks(workflow)["application-regression"]
        self.assertIn("scripts/application_regressions.py", job)
        matrix = job.split("application: [")[1].split("]")[0]
        self.assertCountEqual(matrix.split(", "), set(TARGETS) - {"dashboard"})

    def test_checker_only_failures_and_lowering_are_distinct(self):
        report = {"transpiled": False, "files_scanned": 4, "blockers": []}
        errors = "error[type-check]: /work/tree/main.ts:2:1: TS2307: missing module\n"
        self.assertEqual(measure(report, errors * 2), {"checker": {"TS2307": 2}, "lowering": {}})
        blocker = {"category": "missing-stdlib", "shape": "missing module", "occurrences": 2}
        report["blockers"].append(blocker)
        self.assertEqual(measure(report, errors)["lowering"], {"missing-stdlib: missing module": 2})

    def test_a_panic_or_lost_evidence_cannot_be_a_known_failure(self):
        report = {"transpiled": False, "files_scanned": 4, "blockers": []}
        for change, errors in [
            ({}, ""),
            ({}, "error[type-check]: new diagnostic format"),
            ({"files_scanned": 0, "transpiled": True}, ""),
            ({"abort_file": "(frontend panic)"}, "error[type-check]: main.ts:2:1: TS2307: missing"),
        ]:
            with self.subTest(change=change, errors=errors), self.assertRaises(ValueError):
                measure(report | change, errors)

    def test_command_controls_have_reproducible_outputs_and_reject_a_noop(self):
        import sys
        from application_regressions import check_command

        for entry in TARGETS["smelt"]["entries"]:
            with self.subTest(entry=entry):
                check_command(ROOT / entry, [sys.executable, ROOT / entry])
                with self.assertRaises((ValueError, FileNotFoundError)):
                    check_command(ROOT / entry, [sys.executable, "-c", "pass"])
