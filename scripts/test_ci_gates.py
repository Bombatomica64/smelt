#!/usr/bin/env python3
"""Unit tests for the CI gate scripts. Run: python3 -m unittest discover -s scripts"""

import argparse
import contextlib
import io
import json
import os
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import check_ci_gates
import ci_pin
import check_runtime_needs
import parity_manifest
import parity_pick
import publish_order
import check_clippy_ratchet
import check_library_gate
import ci_affected_packages
import ci_corpus
from pathlib import Path
from unittest import mock
import readme_results


def write(directory, name, text):
    """Write a fixture file and return its path."""
    path = os.path.join(directory, name)
    with open(path, "w", encoding="utf-8") as handle:
        handle.write(text)
    return path


def quietly(function, *args):
    """Call `function` with stdout swallowed."""
    with contextlib.redirect_stdout(io.StringIO()):
        return function(*args)


class LibraryGate(unittest.TestCase):
    """`check_library_gate.py`."""

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.dir = directory.name
        self.baseline = write(self.dir, "base.json", json.dumps({
            "probe_blockers": 2,
            "runtime_passed": 3,
            "runtime_known_failures": ["m::known", "m::also_known"],
            "runtime_total": 5,
            "test_compile_errors": 2,
        }))

    def probe(self, document):
        """Run the probe gate on `document`."""
        path = write(self.dir, "probe.json", json.dumps(document))
        return quietly(check_library_gate.probe_gate, argparse.Namespace(
            baseline=self.baseline, probe=path, diagnostics=None))

    def runtime(self, log):
        """Run the runtime ratchet on a log."""
        path = write(self.dir, "test.log", log)
        return quietly(check_library_gate.runtime_ratchet, argparse.Namespace(
            baseline=self.baseline, log=path))

    def pin(self, log):
        """Run the compile pin on a log."""
        path = write(self.dir, "build.log", log)
        return quietly(check_library_gate.compile_pin, argparse.Namespace(
            baseline=self.baseline, log=path))

    def test_probe_within_and_above_the_baseline(self):
        self.assertEqual(self.probe({"files_with_blockers": 2, "blockers": []}), 0)
        self.assertEqual(self.probe({"files_with_blockers": 3, "blockers": []}), 1)

    def test_probe_stops_on_a_renamed_field(self):
        with self.assertRaises(SystemExit) as caught:
            self.probe({"blocked_files": 0, "blockers": []})
        self.assertIn("files_with_blockers", str(caught.exception))

    def test_runtime_passes_with_only_pinned_failures(self):
        log = ("test m::known ... FAILED\ntest m::also_known ... FAILED\n"
               "test result: FAILED. 3 passed; 2 failed; 0 ignored\n")
        self.assertEqual(self.runtime(log), 0)

    def test_runtime_fails_on_a_new_failure_even_with_a_fix(self):
        log = ("test m::known ... FAILED\ntest m::new ... FAILED\n"
               "test result: FAILED. 4 passed; 2 failed; 0 ignored\n")
        self.assertEqual(self.runtime(log), 1)

    def test_runtime_fails_on_a_lower_pass_count(self):
        log = "test m::known ... FAILED\ntest result: FAILED. 2 passed; 1 failed; 0 ignored\n"
        self.assertEqual(self.runtime(log), 1)

    def test_runtime_fails_on_a_suite_that_did_not_finish(self):
        self.assertEqual(self.runtime("test m::fine ... ok\n"), 1)

    def test_runtime_fails_when_summaries_count_a_failure_the_log_does_not_name(self):
        self.assertEqual(self.runtime("test result: FAILED. 3 passed; 1 failed; 0 ignored\n"), 1)

    def test_runtime_reads_coloured_logs(self):
        log = ("test m::new ... \x1b[31mFAILED\x1b[0m\n"
               "test result: \x1b[31mFAILED\x1b[0m. 3 passed; 1 failed; 0 ignored\n")
        self.assertEqual(self.runtime(log), 1)

    def test_runtime_fails_when_a_test_vanishes_behind_a_fixed_pin(self):
        # Four tests: three pass and `m::pinned` is a pinned failure. In the new
        # log `m::c` is gone (no longer discovered or lowered) and `m::pinned`
        # passes, so passes stay at the floor and nothing new fails. Only the
        # total sees the lost test.
        self.baseline = write(self.dir, "four.json", json.dumps({
            "runtime_passed": 3,
            "runtime_known_failures": ["m::pinned"],
            "runtime_total": 4,
        }))
        log = ("test m::a ... ok\ntest m::b ... ok\ntest m::pinned ... ok\n"
               "test result: ok. 3 passed; 0 failed; 0 ignored\n")
        self.assertEqual(self.runtime(log), 1)

    def test_runtime_fails_on_a_new_test_until_the_total_is_bumped(self):
        log = ("test m::known ... FAILED\ntest m::also_known ... FAILED\n"
               "test result: FAILED. 4 passed; 2 failed; 0 ignored\n")
        self.assertEqual(self.runtime(log), 1)

    def test_runtime_passes_a_fixed_pin_at_the_same_total(self):
        log = ("test m::known ... FAILED\n"
               "test result: FAILED. 4 passed; 1 failed; 0 ignored\n")
        self.assertEqual(self.runtime(log), 0)

    def test_runtime_stops_on_a_baseline_without_its_fields(self):
        self.baseline = write(self.dir, "old.json", json.dumps({"runtime_passed": 3}))
        with self.assertRaises(SystemExit):
            self.runtime("test result: ok. 3 passed; 0 failed; 0 ignored\n")
        self.baseline = write(self.dir, "no_total.json", json.dumps({
            "runtime_passed": 3, "runtime_known_failures": []}))
        with self.assertRaises(SystemExit) as caught:
            self.runtime("test result: ok. 3 passed; 0 failed; 0 ignored\n")
        self.assertIn("runtime_total", str(caught.exception))

    def test_compile_pin_is_exact(self):
        two = ("\x1b[1m\x1b[31merror[E0308]\x1b[0m: mismatched\nerror: bad\n"
               "error: could not compile `x` due to 2 previous errors\n")
        self.assertEqual(self.pin(two), 0)
        self.assertEqual(self.pin("error[E0308]: mismatched\n"), 1)
        self.assertEqual(self.pin(two + "error[E0599]: no method\n"), 1)


class AffectedPackages(unittest.TestCase):
    """`ci_affected_packages.py`: an `examples/`-only change runs every reader."""

    def test_an_examples_change_selects_both_crates_that_read_the_corpus(self):
        directories = {"smelt-transpiler": Path("crates/smelt-transpiler"),
                       "smelt-codegen-rust": Path("crates/smelt-codegen-rust")}
        dependents = {"smelt-codegen-rust": {"smelt-transpiler"}, "smelt-transpiler": set()}
        mode, packages, _ = ci_affected_packages.select(
            ["examples/typescript/end-to-end/01_number/expected.rs"], directories, dependents)
        self.assertEqual((mode, packages), ("some", ["smelt-codegen-rust", "smelt-transpiler"]))

    def test_a_crate_reading_an_unmapped_root_directory_is_named(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for name in ("examples", "docs", "crates/a/src", "crates/b/tests", "crates/c/tests/fixtures"):
                (root / name).mkdir(parents=True)
            write(directory, "crates/a/src/t.rs", 'let p = dir.join("../../docs");\n')
            write(directory, "crates/b/tests/t.rs", 'smelt(&["build", "examples/x/Smelt.toml"]);\n'
                  'let s = scratch.join("docs");\n')
            write(directory, "crates/c/tests/fixtures/t.rs", '"../../docs"\n')
            found = check_ci_gates.uncovered_reads(root)
        self.assertEqual(len(found), 2, found)
        self.assertIn("crates/a reads `docs/`", found[0])
        self.assertIn("crates/b reads `examples/`", found[1])

    def test_a_read_of_another_crate_needs_a_dependency_or_a_rule(self):
        with tempfile.TemporaryDirectory() as directory:
            write(directory, "Cargo.toml", '[workspace]\nmembers = ["crates/a", "crates/b", "crates/c"]\n')
            for name, dependencies in (("a", ""), ("b", '[dev-dependencies]\na = "1"\n'), ("c", "")):
                (Path(directory) / f"crates/{name}/src").mkdir(parents=True)
                write(directory, f"crates/{name}/Cargo.toml", f'[package]\nname = "{name}"\n{dependencies}')
            write(directory, "crates/b/src/t.rs", 'include_str!("../../a/src/x.txt");\n')
            write(directory, "crates/c/src/t.rs", 'include_str!("../../a/src/x.txt"); root.join("crates/b/y");\n')
            with mock.patch.dict(ci_affected_packages.PATH_RULES, {"crates/b/": ("c",)}):
                found = check_ci_gates.uncovered_sibling_reads(Path(directory))
        self.assertEqual(len(found), 1, found)
        self.assertIn("c reads `crates/a/src/x.txt`", found[0])

    def test_a_fixture_change_selects_every_crate_that_runs_or_reads_it(self):
        root = Path(__file__).resolve().parent.parent
        directories, dependents = ci_affected_packages.workspace_graph(check_ci_gates.workspace_metadata(root))
        mode, packages, _ = ci_affected_packages.select(
            ["crates/smelt-transpiler/tests/fixtures/node-parity/x.ts"], directories, dependents)
        self.assertEqual(mode, "some")
        self.assertLessEqual(
            {"smelt-codegen-rust", "smelt-frontend-ts", "smelt-transpiler"}, set(packages))

    def test_the_repository_maps_every_read_it_makes(self):
        root = Path(__file__).resolve().parent.parent
        self.assertEqual(check_ci_gates.uncovered_reads(root), [])
        self.assertEqual(check_ci_gates.uncovered_sibling_reads(root), [])


class ReadmeResults(unittest.TestCase):
    """`readme_results.py`: the README tables follow the CI pins and baselines."""

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = directory.name
        os.makedirs(os.path.join(self.root, ".github/workflows"))
        os.makedirs(os.path.join(self.root, "blocker-logs"))
        pins = "".join(
            f'          grep -F "test result: {status}. {passed} passed; {failed} failed;" {lib}-tests.log\n'
            for lib, status, passed, failed in (
                ("remeda", "ok", 10, 0), ("radash", "FAILED", 8, 2),
                ("ts-pattern", "FAILED", 437, 1), ("date-fns", "ok", 330, 0)))
        write(self.root, readme_results.CI, "jobs:\n" + pins)
        for _, path, _ in readme_results.RATCHETED_LIBRARIES:
            write(self.root, path, json.dumps({
                "runtime_passed": 5, "runtime_known_failures": ["m::x"], "runtime_total": 6}))
        counts = {"concrete": 3, "generic": 1, "erased": 1}
        for _, path in readme_results.TYPEDNESS_BASELINES:
            write(self.root, path, json.dumps({
                "total": {kind: counts for kind in readme_results.KINDS},
                "programs": {"a.ts": None, "b.ts": None}}))
        for _, path, _ in readme_results.UNKNOWN_BASELINES:
            write(self.root, path, json.dumps({
                "files_scanned": 2,
                "category_totals": {"runtime-prelude": 1, "legitimate-boundary": 2,
                                    "avoidable-erasure": 0}}))
        regions = "".join(f"<!-- results:{name}:begin -->\nold\n<!-- results:{name}:end -->\n\n"
                          for name in readme_results.TABLES)
        write(self.root, readme_results.README, "# Title\n\n" + regions)

    def test_a_stale_table_is_named_and_a_render_is_current(self):
        self.assertEqual(readme_results.stale_tables(self.root), list(readme_results.TABLES))
        with open(os.path.join(self.root, readme_results.README), encoding="utf-8") as handle:
            rendered = readme_results.render(self.root, handle.read())
        write(self.root, readme_results.README, rendered)
        self.assertEqual(readme_results.stale_tables(self.root), [])
        self.assertIn("| ts-pattern | exactly 437 passed, 1 failed (pinned) |", rendered)
        self.assertIn("| date-fns | exactly 330 passed, 0 failed (pinned) |", rendered)
        self.assertIn("6 tests; at least 5 passed; 1 named tests allowed to fail", rendered)
        self.assertIn("examples, 2 programs", rendered)
        self.assertIn("| values | 3 | 1 | 1 | 20.0% |", rendered)

    def test_a_moved_pin_makes_the_rendered_table_stale(self):
        with open(os.path.join(self.root, readme_results.README), encoding="utf-8") as handle:
            write(self.root, readme_results.README, readme_results.render(self.root, handle.read()))
        ci = os.path.join(self.root, readme_results.CI)
        with open(ci, encoding="utf-8") as handle:
            text = handle.read()
        write(self.root, readme_results.CI, text.replace("437 passed; 1 failed", "438 passed; 0 failed"))
        self.assertEqual(readme_results.stale_tables(self.root), ["suites"])

    def test_a_lost_pin_or_marker_stops_the_render(self):
        write(self.root, readme_results.CI, "jobs:\n")
        with self.assertRaises(SystemExit):
            readme_results.stale_tables(self.root)
        write(self.root, readme_results.README, "# no markers\n")
        with self.assertRaises(SystemExit):
            readme_results.render(self.root, "# no markers\n")

    def test_a_library_pinned_twice_stops_the_render(self):
        line = 'grep -F "test result: ok. 1 passed; 0 failed;" remeda-tests.log\n'
        with self.assertRaises(SystemExit):
            readme_results.ci_pins(line + line)


def message(crate, code, level="warning", line=1, file_name="src/lib.rs"):
    """A cargo `compiler-message` line."""
    return json.dumps({
        "reason": "compiler-message",
        "manifest_path": f"/repo/crates/{crate}/Cargo.toml",
        "message": {
            "level": level,
            "message": "text",
            "rendered": f"{level}: {code}",
            "code": {"code": code},
            "spans": [{"is_primary": True, "file_name": file_name,
                       "line_start": line, "column_start": 1}],
        },
    })


ARTIFACT = json.dumps({"reason": "compiler-artifact"})


class ClippyRatchet(unittest.TestCase):
    """`check_clippy_ratchet.py`."""

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.dir = directory.name
        self.baseline = os.path.join(self.dir, "baseline.json")
        check_clippy_ratchet.write_baseline(self.baseline, {"a": {"clippy::x": 2}})

    def run_gate(self, lines, status=0, *extra):
        """Run the gate over a message stream."""
        path = write(self.dir, "clippy.json", "\n".join(lines) + "\n")
        return quietly(check_clippy_ratchet.main, [
            "--baseline", self.baseline, "--messages", path,
            "--cargo-status", str(status), *extra])

    def test_equal_counts_pass(self):
        lines = [ARTIFACT, message("a", "clippy::x", line=1), message("a", "clippy::x", line=2)]
        self.assertEqual(self.run_gate(lines), 0)

    def test_a_site_seen_from_two_targets_counts_once(self):
        site = message("a", "clippy::x", line=1)
        self.assertEqual(self.run_gate([ARTIFACT, site, site, site]), 0)

    def test_a_site_reached_through_a_path_attribute_counts_once(self):
        lines = [ARTIFACT,
                 message("a", "clippy::x", line=1, file_name="tests/common/mod.rs"),
                 message("a", "clippy::x", line=1, file_name="tests/cli/../common/mod.rs"),
                 message("a", "clippy::x", line=2, file_name="tests/common/mod.rs"),
                 message("a", "clippy::x", line=2, file_name="tests/cli/../common/mod.rs")]
        self.assertEqual(self.run_gate(lines), 0)

    def test_a_rise_fails(self):
        lines = [ARTIFACT] + [message("a", "clippy::x", line=n) for n in (1, 2, 3)]
        self.assertEqual(self.run_gate(lines), 1)

    def test_a_lint_new_to_a_crate_fails(self):
        self.assertEqual(self.run_gate([ARTIFACT, message("b", "clippy::x")]), 1)

    def test_an_error_fails(self):
        self.assertEqual(self.run_gate([ARTIFACT, message("a", "clippy::y", level="error")]), 1)

    def test_a_nonzero_cargo_exit_fails(self):
        self.assertEqual(self.run_gate([ARTIFACT], status=101), 1)

    def test_a_run_that_compiled_nothing_fails(self):
        self.assertEqual(self.run_gate(["not json"], status=0), 1)

    def test_update_takes_a_fall_and_refuses_a_rise(self):
        self.assertEqual(self.run_gate([ARTIFACT, message("a", "clippy::x")], 0, "--update"), 0)
        with open(self.baseline, encoding="utf-8") as handle:
            self.assertEqual(json.load(handle)["counts"], {"a": {"clippy::x": 1}})
        lines = [ARTIFACT] + [message("a", "clippy::x", line=n) for n in (1, 2)]
        self.assertEqual(self.run_gate(lines, 0, "--update"), 1)
        with open(self.baseline, encoding="utf-8") as handle:
            self.assertEqual(json.load(handle)["counts"], {"a": {"clippy::x": 1}})


GOOD_CI = """on: push
jobs:
  ci-gates:
    steps:
      - run: cargo fmt --all -- --check
  lint:
    steps:
      - run: cargo clippy --workspace --all-targets > c.json; python3 scripts/check_clippy_ratchet.py
      - run: cargo check -p smelt-transpiler --lib --no-default-features
  build:
    steps:
      - run: cargo nextest archive --workspace --archive-file t.tar.zst
      - run: cargo test --doc --workspace
  sandbox:
    env: {SMELT_REQUIRE_SANDBOX: "1"}
  test:
    env: {SMELT_REQUIRE_SANDBOX: "1"}
    strategy: {matrix: {shard: [ 1, 2 ]}}
    steps:
      - run: cargo nextest run $NEXTEST_META --partition hash:${{ matrix.shard }}/2 --no-fail-fast
      - if: ${{ github.event_name == 'pull_request' && needs.build.outputs.full == 'false' }}
        run: echo "SMELT_PARITY_MANIFEST_READ=target/parity/manifest.txt" >> "$GITHUB_ENV"
      - uses: actions/cache/restore@v6
        with: {path: target/parity/manifest.txt}
  parity-manifest:
    needs: test
    if: ${{ github.event_name == 'push' && github.ref == 'refs/heads/main' }}
    steps:
      - uses: actions/cache/save@v6
        with: {path: target/parity/manifest.txt}
  runtime-tiers:
    steps:
      - run: cargo nextest run $NEXTEST_META --run-ignored only -E 'binary_id(smelt-codegen-rust::runtime_tiers)'
  random-programs:
    steps:
      - env:
          SMELT_REQUIRE_SANDBOX: "1"
        run: cargo nextest run $NEXTEST_META --run-ignored only -E 'binary_id(smelt-codegen-rust::random_programs)'
  package:
    steps:
      - run: scripts/publish-crates.sh
  corpus-gen:
    steps:
      - run: python3 scripts/ci_corpus.py generate "$LIBRARY"
      - with:
          name: corpus-gen-${{ matrix.library }}
      - run: python3 scripts/ci_corpus.py diff "$LIBRARY" --base "$base" --out r.json
  corpus-identity:
    steps:
      - run: python3 scripts/ci_corpus.py report corpus-diff --full false --comment
  remeda-regression:
    steps:
      - run: python3 scripts/ci_corpus.py generate remeda
  radash-regression:
    steps:
      - run: python3 scripts/ci_corpus.py generate radash
  ts-pattern-build:
    steps:
      - run: python3 scripts/ci_corpus.py generate ts-pattern
  date-fns-build:
    steps:
      - run: python3 scripts/ci_corpus.py generate date-fns
  es-toolkit-regression:
    steps:
      - run: python3 scripts/ci_corpus.py generate es-toolkit
      - name: Generated tests compile (cargo test --no-run)
        run: |
          RUSTFLAGS=-Awarnings cargo test --no-run \\
            --manifest-path dist/Cargo.toml
          echo "cargo test exit status"
      - run: python3 scripts/check_library_gate.py runtime-ratchet
  hono:
    steps:
      - run: python3 scripts/ci_corpus.py generate hono
      - run: python3 scripts/check_library_gate.py compile-pin
  reports:
    steps:
@REPORTS@"""

GOOD_CI = GOOD_CI.replace("@REPORTS@", "".join(
    f"      - run: smelt report --baseline {baseline} --fail-on-regression\n"
    for baseline in check_ci_gates.ERASURE_BASELINES))

GOOD_COVERAGE = """on: push
jobs:
  coverage:
    env: {SMELT_REQUIRE_SANDBOX: "1"}
"""


def crate(name, *dependencies, publish=None, dev=(), registry=()):
    """A `cargo metadata` package: path dependencies, dev ones, registry ones."""
    return {
        "name": name,
        "publish": publish,
        "dependencies": [{"name": dep, "kind": None, "path": f"/ws/{dep}"} for dep in dependencies]
        + [{"name": dep, "kind": "dev", "path": f"/ws/{dep}"} for dep in dev]
        + [{"name": dep, "kind": None} for dep in registry],
    }


class PublishOrder(unittest.TestCase):
    """`publish_order.py`."""

    def test_every_crate_follows_its_path_dependencies(self):
        order, blocked = publish_order.plan([
            crate("top", "mid", "serde"), crate("mid", "base"), crate("base")])
        self.assertEqual(order, ["base", "mid", "top"])
        self.assertEqual(blocked, {})

    def test_a_dev_dependency_does_not_order_or_block(self):
        order, blocked = publish_order.plan([crate("a", dev=["b"]), crate("b", "a")])
        self.assertEqual(order, ["a", "b"])
        self.assertEqual(blocked, {})

    def test_a_crate_on_an_unpublishable_one_is_blocked_and_so_are_its_users(self):
        order, blocked = publish_order.plan([
            crate("private", publish=[]), crate("mid", "private"), crate("top", "mid"), crate("free")])
        self.assertEqual(order, ["free"])
        self.assertEqual(blocked, {"mid": "private", "top": "mid"})

    def test_a_registry_dependency_patched_to_a_member_does_not_order_or_block(self):
        # The workspace-hack: members name the crates.io stub, `[patch]` swaps in
        # the unpublishable member, and packaging keeps the registry stub.
        order, blocked = publish_order.plan([
            crate("workspace-hack", publish=[]), crate("a", registry=["workspace-hack"])])
        self.assertEqual(order, ["a"])
        self.assertEqual(blocked, {})

    def test_a_cycle_stops(self):
        with self.assertRaises(SystemExit):
            publish_order.plan([crate("a", "b"), crate("b", "a")])


class CiPin(unittest.TestCase):
    """`ci_pin.py`."""

    CONFIG = {"tools": {"node": "1.2.3"},
              "libraries": [{"name": "lib", "repo": "o/lib", "ref": "abc"}]}

    def test_reads_each_kind(self):
        self.assertEqual(ci_pin.pin(self.CONFIG, "tool", "node"), "1.2.3")
        self.assertEqual(ci_pin.pin(self.CONFIG, "ref", "lib"), "abc")
        self.assertEqual(ci_pin.pin(self.CONFIG, "repo", "lib"), "o/lib")

    def test_an_unknown_name_is_an_error(self):
        with self.assertRaises(KeyError):
            ci_pin.pin(self.CONFIG, "ref", "missing")

    def test_the_real_file_holds_what_ci_asks_for(self):
        with open(ci_pin.CONFIG, encoding="utf-8") as handle:
            config = json.load(handle)
        for tool in ("node", "typescript", "antt"):
            self.assertTrue(ci_pin.pin(config, "tool", tool))
        for library in ("remeda", "radash", "hono", "es-toolkit"):
            self.assertRegex(ci_pin.pin(config, "ref", library), r"^[0-9a-f]{40}$")


class CiGates(unittest.TestCase):
    """`check_ci_gates.py`."""

    def test_examples_avoidable_erasure_must_be_zero(self):
        clean = {"category_totals": {"legitimate-boundary": 3, "runtime-prelude": 9}}
        self.assertEqual(check_ci_gates.examples_erasure_violations(clean), [])
        zero = {"category_totals": {"avoidable-erasure": 0}}
        self.assertEqual(check_ci_gates.examples_erasure_violations(zero), [])
        risen = {"category_totals": {"avoidable-erasure": 2}}
        self.assertEqual(len(check_ci_gates.examples_erasure_violations(risen)), 1)

    def test_the_good_workflow_passes(self):
        self.assertEqual(check_ci_gates.workflow_violations("ci.yml", GOOD_CI), [])

    def test_continue_on_error_is_refused(self):
        text = GOOD_CI.replace("      - run: python3 scripts/check_library_gate.py compile-pin",
                               "      - name: Quiet\n        continue-on-error: true\n"
                               "        run: python3 scripts/check_library_gate.py compile-pin")
        found = check_ci_gates.workflow_violations("ci.yml", text)
        self.assertEqual(len(found), 1, found)
        self.assertIn("Quiet", found[0])

    def test_an_erasure_baseline_that_does_not_block_is_refused(self):
        self.assertIn("blocker-logs/typedness-baseline-hono.json", check_ci_gates.ERASURE_BASELINES)
        for baseline in check_ci_gates.ERASURE_BASELINES:
            step = f"      - run: smelt report --baseline {baseline} --fail-on-regression\n"
            self.assertIn(step, GOOD_CI)
            for quiet in (step.replace(" --fail-on-regression", ""),
                          step.replace("\n", " || true\n"),
                          step.replace("--fail-on-regression", "# --fail-on-regression"),
                          ""):
                with self.subTest(baseline=baseline, step=quiet):
                    found = check_ci_gates.workflow_violations("ci.yml", GOOD_CI.replace(step, quiet))
                    self.assertEqual(len(found), 1, found)
                    self.assertIn(baseline, found[0])

    def test_the_allowed_continue_on_error_is_exactly_that_step(self):
        steps = ("jobs:\n  compat:\n    steps:\n      - name: Run\n        id: {}\n"
                 "        continue-on-error: true\n")
        self.assertEqual(
            check_ci_gates.workflow_violations("compat.yml", steps.format("generated-tests")), [])
        self.assertEqual(
            len(check_ci_gates.workflow_violations("compat.yml", steps.format("other"))), 1)

    def test_removing_strict_mode_from_a_job_is_refused(self):
        text = GOOD_CI.replace('  test:\n    env: {SMELT_REQUIRE_SANDBOX: "1"}\n', "  test:\n    env: {}\n")
        self.assertEqual(len(check_ci_gates.workflow_violations("ci.yml", text)), 1)
        self.assertEqual(check_ci_gates.workflow_violations("coverage.yml", GOOD_COVERAGE), [])
        self.assertEqual(len(check_ci_gates.workflow_violations(
            "coverage.yml", GOOD_COVERAGE.replace('{SMELT_REQUIRE_SANDBOX: "1"}', "{}"))), 1)

    def test_removing_a_gate_step_is_refused(self):
        for gate in ("check_clippy_ratchet.py", "publish-crates.sh", "runtime-ratchet", "compile-pin",
                     "cargo test --doc",
                     "cargo fmt --all -- --check", "--no-default-features", "ci_corpus.py report",
                     "ci_corpus.py diff", "name: corpus-gen-", "ci_corpus.py generate radash"):
            found = check_ci_gates.workflow_violations("ci.yml", GOOD_CI.replace(gate, "true"))
            self.assertEqual(len(found), 1, (gate, found))

    def test_a_test_no_shard_runs_is_refused(self):
        for before, after in (("[ 1, 2 ]", "[ 1 ]"), ("/2 --no-fail-fast", "/3 --no-fail-fast"),
                              (" --no-fail-fast", " -E 'not test(slow)'")):
            text = GOOD_CI.replace(before, after)
            self.assertNotEqual(text, GOOD_CI)
            self.assertEqual(len(check_ci_gates.workflow_violations("ci.yml", text)), 1, after)

    def test_a_second_workspace_compile_is_refused(self):
        for command in ("cargo build --bin smelt", "cargo test -p smelt-codegen-rust",
                        "cargo +nightly clippy --workspace", "cargo check"):
            text = GOOD_CI.replace("      - run: scripts/publish-crates.sh",
                                   f"      - run: {command}\n      - run: scripts/publish-crates.sh")
            found = check_ci_gates.workflow_violations("ci.yml", text)
            self.assertEqual(len(found), 1, (command, found))
            self.assertIn("job `package` compiles the workspace", found[0])

    def test_lint_waiting_on_build_is_refused(self):
        text = GOOD_CI.replace("  lint:\n", "  lint:\n    needs: build\n")
        found = check_ci_gates.workflow_violations("ci.yml", text)
        self.assertEqual(len(found), 1, found)
        self.assertIn("runs beside `build`", found[0])

    def test_clippy_back_in_build_is_refused(self):
        clippy = "      - run: cargo clippy --workspace --all-targets > c.json; python3 scripts/check_clippy_ratchet.py\n"
        text = GOOD_CI.replace(clippy, "").replace(
            "      - run: cargo test --doc --workspace\n", "      - run: cargo test --doc --workspace\n" + clippy)
        found = check_ci_gates.workflow_violations("ci.yml", text)
        self.assertEqual(len(found), 1, found)
        self.assertIn("job `lint` no longer runs the clippy ratchet", found[0])

    def test_a_nextest_run_outside_the_archive_is_refused(self):
        text = GOOD_CI.replace("--run-ignored only", "", 1).replace("run $NEXTEST_META", "run", 1)
        found = check_ci_gates.workflow_violations("ci.yml", text)
        self.assertEqual(len(found), 1, found)
        self.assertIn("without the archive", found[0])

    def test_a_parity_manifest_outside_its_conditions_is_refused(self):
        read_if = f"      - {check_ci_gates.MANIFEST_READ_IF}\n        run: echo"
        save = "      - uses: actions/cache/save@v6\n        with: {path: target/parity/manifest.txt}\n"
        save_if = f"    {check_ci_gates.MANIFEST_SAVE_IF}\n"
        strict = '  test:\n    env: {SMELT_REQUIRE_SANDBOX: "1"'
        for old, new, said in (
                (read_if, "      - run: echo", "outside an unlabelled"),
                (read_if, read_if.replace(" && needs.build.outputs.full == 'false'", ""), "outside an unlabelled"),
                (strict, strict + ", SMELT_PARITY_MANIFEST_READ: x", "in every run"),
                (strict, strict + ", SMELT_PARITY_CACHE: x", "mutable parity cache"),
                ("on: push\n", "on: push\nenv: {SMELT_PARITY_MANIFEST_READ: x}\n", "in every job"),
                ("actions/cache/restore@v6", "actions/cache@v6", "job `test` saves"),
                ("  package:\n    steps:\n", "  package:\n    steps:\n" + save, "job `package` saves"),
                (save_if, "", "did not all pass"),
                (save_if, save_if.replace("push", "pull_request"), "did not all pass"),
                ("    needs: test\n", "", "did not all pass")):
            with self.subTest(old=old, new=new):
                self.assertIn(old, GOOD_CI)
                found = check_ci_gates.workflow_violations("ci.yml", GOOD_CI.replace(old, new, 1))
                self.assertEqual(len(found), 1, found)
                self.assertIn(said, found[0])

    def test_kept_programs_outside_their_conditions_are_refused(self):
        store = (f"  package:\n    steps:\n      - {check_ci_gates.MANIFEST_SAVE_IF}\n"
                 "        uses: actions/upload-artifact@v7\n        with: {name: kept-programs-1}\n"
                 f"      - {check_ci_gates.NOT_NIGHTLY_IF}\n"
                 "        run: python3 scripts/kept_programs.py fetch kept-programs-1\n")
        good = GOOD_CI.replace("  package:\n    steps:\n", store, 1)
        self.assertEqual(check_ci_gates.workflow_violations("ci.yml", good), [])
        for old, new, said in (
                (check_ci_gates.MANIFEST_SAVE_IF, "if: ${{ always() }}", "outside a push to main"),
                (check_ci_gates.NOT_NIGHTLY_IF, "if: ${{ always() }}", "compiles everything")):
            with self.subTest(said=said):
                (found,) = check_ci_gates.workflow_violations("ci.yml", store.replace(old, new, 1).join(
                    good.split(store)))
                self.assertIn(said, found)

    def test_shared_servers_in_the_nightly_run_are_refused(self):
        share = (f"  package:\n    steps:\n      - {check_ci_gates.NOT_NIGHTLY_IF}\n"
                 "        run: echo SMELT_SHARED_SERVERS=x\n")
        good = GOOD_CI.replace("  package:\n    steps:\n", share, 1)
        self.assertEqual(check_ci_gates.workflow_violations("ci.yml", good), [])
        (found,) = check_ci_gates.workflow_violations(
            "ci.yml", good.replace(check_ci_gates.NOT_NIGHTLY_IF, "if: ${{ always() }}", 1))
        self.assertIn("shares servers", found)

    def test_literal_pins_are_refused(self):
        for text in ("run: npm install --global typescript@5.9.3\n",
                     "        node-version: '24.21.0'\n",
                     "run: git checkout 3c80f28bb394edbf89f1fc9978571dec8ed20edc\n",
                     "uses: dtolnay/rust-toolchain@stable\n"):
            self.assertEqual(len(check_ci_gates.pin_violations("x.yml", text)), 1, text)
        self.assertEqual(check_ci_gates.pin_violations(
            "x.yml", "node-version: ${{ steps.pins.outputs.node }}\n"), [])

    def test_a_proofs_workflow_that_misses_the_prover_is_refused(self):
        root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
        with open(os.path.join(root, ".github/workflows/proofs.yml"), encoding="utf-8") as handle:
            text = handle.read()
        self.assertEqual(check_ci_gates.proof_violations(text, root), [])
        for part in ("check_proofs.py --build", "- 'crates/smelt-mir/src/opt/index_bounds/**'"):
            self.assertEqual(len(check_ci_gates.proof_violations(text.replace(part, ""), root)), 1)
        with tempfile.TemporaryDirectory() as empty:
            self.assertEqual(len(check_ci_gates.proof_violations(text, empty)), len(check_ci_gates.PROOF_PATHS))

    def test_every_tier_runs_by_pattern(self):
        tiers = check_ci_gates.tier_violations
        self.assertEqual(tiers(["a_runtime", "new_runtime"], GOOD_CI), [])
        for broken in (GOOD_CI.replace("binary_id(smelt-codegen-rust::runtime_tiers)", "binary(a_runtime)"),
                       GOOD_CI.replace("--run-ignored only", ""),
                       GOOD_CI.replace("  runtime-tiers:", "  tiers:")):
            self.assertIn("no longer runs every", tiers(["a_runtime"], broken)[0])

    def test_the_large_random_program_run_is_kept(self):
        for lost in ("binary_id(smelt-codegen-rust::random_programs)", "  random-programs:"):
            found = check_ci_gates.workflow_violations("ci.yml", GOOD_CI.replace(lost, "  gone:"))
            self.assertTrue(any("random-programs" in violation for violation in found), found)

    def test_an_undeclared_test_module_is_refused(self):
        undeclared = check_ci_gates.undeclared_test_modules
        main = "//! Doc.\n\n#[path = \"../harness/mod.rs\"]\nmod harness;\n\nmod a_runtime;\nmod b_runtime;\n"
        self.assertEqual(undeclared("t/runtime_tiers", main, ["a_runtime", "b_runtime"]), [])
        found = undeclared("t/runtime_tiers", main, ["a_runtime", "b_runtime", "c_runtime"])
        self.assertEqual(len(found), 1, found)
        self.assertIn("mod c_runtime;", found[0])
        found = undeclared("t/runtime_tiers", main, ["a_runtime"], ["t/d_runtime.rs"])
        self.assertEqual(len(found), 1, found)
        self.assertIn("does not run", found[0])

    def test_silent_skips_are_found(self):
        for source in (
            "    let Some(python) = discovered_python() else {\n        return Ok(());\n    };\n",
            "    if !node_runs_typescript() {\n        return Ok(());\n    }\n",
            '    if Command::new("tsc").output().is_err() {\n        return;\n    }\n',
            "    if backend.availability() != BackendAvailability::Available {\n        return Ok(());\n    }\n",
        ):
            self.assertEqual(len(check_ci_gates.test_source_violations("t.rs", source)), 1, source)

    def test_a_routed_skip_passes(self):
        source = ('    if !node_runs_typescript() {\n'
                  '        return missing_prerequisite("t", "node");\n    }\n')
        self.assertEqual(check_ci_gates.test_source_violations("t.rs", source), [])


class CiCorpus(unittest.TestCase):
    """`ci_corpus.py`."""

    def test_compare_names_each_added_removed_and_changed_file(self):
        base = {"src/a.rs": b"a", "src/b.rs": b"b", "Cargo.toml": b"t"}
        new = {"src/a.rs": b"a", "src/b.rs": b"B", "src/c.rs": b"c"}
        self.assertEqual(ci_corpus.compare(base, new),
                         {"added": ["src/c.rs"], "removed": ["Cargo.toml"], "changed": ["src/b.rs"]})
        self.assertEqual(ci_corpus.compare(base, dict(base)), {"added": [], "removed": [], "changed": []})

    def test_cargo_output_is_not_generated_output(self):
        with tempfile.TemporaryDirectory() as root:
            for name in ("src/lib.rs", "target/debug/x", "Cargo.lock", ".hidden"):
                path = Path(root) / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(b"x")
            self.assertEqual(sorted(ci_corpus.generated_files(Path(root))), [".hidden", "src/lib.rs"])
            self.assertEqual(ci_corpus.generated_files(Path(root) / "absent"), {})

    def test_base_walks_past_commits_no_run_saw(self):
        runs = {"c2": ["success"], "c3": ["success"]}.get
        self.assertEqual(ci_corpus.select_base(["c1", "c2", "c3"], runs, {"c2": 7})[:2], ("c2", 7))
        self.assertEqual(ci_corpus.select_base(["c1", "c2"], lambda _: [], {"c2": 7})[:2], ("c2", 7))

    def test_base_stops_at_a_run_without_output(self):
        runs = {"c1": ["in_progress"], "c2": ["success"]}.get
        commit, run, reason = ci_corpus.select_base(["c1", "c2"], runs, {"c2": 7})
        self.assertEqual((commit, run), (None, None))
        self.assertIn("in_progress", reason)

    def test_no_output_on_main_yet_is_a_skip(self):
        commit, _, reason = ci_corpus.select_base(["c1", "c2"], lambda _: [], {})
        self.assertIsNone(commit)
        self.assertIn("first runs", reason)

    def results(self, **statuses):
        """One result per library: identical unless `statuses` says otherwise."""
        rows = []
        for library in ci_corpus.LIBRARIES:
            status = statuses.get(library.replace("-", "_"), "identical")
            row = {"library": library, "status": status, "reason": "main's output at abc",
                   "added": [], "removed": [], "changed": []}
            if status == "differs":
                row["changed"] = ["src/lib.rs"]
            rows.append(row)
        return rows

    def test_identical_and_skipped_pass(self):
        expected = list(ci_corpus.LIBRARIES)
        self.assertEqual(ci_corpus.render(self.results(), expected, None)[1], [])
        self.assertEqual(ci_corpus.render(self.results(hono="skipped"), expected, None)[1], [])

    def report(self, labels, runs, full=False, **statuses):
        """`report`'s exit status and output, with GitHub answering `labels` and `runs`.

        `runs` is (event, head, status, conclusion) per ci.yml run; an exception
        in place of either answer is a question that got none.
        """
        def answer(path):
            if "/pulls/7" in path:
                if isinstance(labels, Exception):
                    raise labels
                return [{"labels": [{"name": name} for name in labels]}]
            if isinstance(runs, Exception):
                raise runs
            query = dict(part.split("=") for part in path.split("?")[1].split("&"))
            return [{"workflow_runs": [
                {"html_url": f"https://ci/{index}", "status": status, "conclusion": conclusion}
                for index, (event, head, status, conclusion) in enumerate(runs)
                if event == query["event"] and head == query["head_sha"]]}]

        env = {"GITHUB_REPOSITORY": "o/r", "PR_NUMBER": "7", "HEAD_SHA": "head"}
        out = io.StringIO()
        with tempfile.TemporaryDirectory() as root, mock.patch.dict(os.environ, env), \
                mock.patch.object(ci_corpus, "gh_json", answer), contextlib.redirect_stdout(out):
            os.environ.pop("GITHUB_STEP_SUMMARY", None)
            for row in self.results(**statuses):
                (Path(root) / f"{row['library']}.json").write_text(json.dumps(row))
            return ci_corpus.report(Path(root), full, False, None), out.getvalue()

    GREEN = ("workflow_dispatch", "head", "completed", "success")

    def test_a_difference_without_the_label_fails(self):
        status, output = self.report([], [self.GREEN], hono="differs")
        self.assertEqual(status, 1)
        self.assertIn("::error::generated output of hono differs", output)
        self.assertIn("lacks the `run-regressions` label", output)
        self.assertIn("changed: `src/lib.rs`", output)

    def test_a_label_added_later_passes_and_names_its_full_run(self):
        status, output = self.report(["run-regressions"], [self.GREEN], hono="differs")
        self.assertEqual(status, 0, output)
        self.assertIn("compile and run the change in https://ci/0", output)

    def test_a_label_without_a_green_full_run_on_this_head_fails(self):
        for run in (None,
                    ("workflow_dispatch", "older", "completed", "success"),
                    ("pull_request", "head", "completed", "success"),
                    ("workflow_dispatch", "head", "in_progress", None),
                    ("workflow_dispatch", "head", "completed", "failure")):
            with self.subTest(run=run):
                status, output = self.report(["run-regressions"], [run] if run else [], hono="differs")
                self.assertEqual(status, 1)
                self.assertIn("no full run is green on head", output)

    def test_no_answer_from_github_fails(self):
        silent = subprocess.CalledProcessError(1, "gh", stderr="HTTP 502")
        for labels, runs in ((silent, [self.GREEN]), (["run-regressions"], silent)):
            status, output = self.report(labels, runs, hono="differs")
            self.assertEqual(status, 1)
            self.assertIn("HTTP 502", output)

    def test_github_is_asked_only_about_a_difference_in_a_quick_run(self):
        asked = AssertionError("GitHub was asked")
        self.assertEqual(self.report(asked, asked)[0], 0)
        self.assertEqual(self.report(asked, asked, full=True, hono="differs")[0], 0)

    def test_a_missing_result_fails_even_with_the_label(self):
        expected = list(ci_corpus.LIBRARIES)
        failures = ci_corpus.render(self.results()[1:], expected, "this run")[1]
        self.assertEqual(len(failures), 1, failures)
        self.assertIn(expected[0], failures[0])

    def test_prepare_edits_the_clones_like_the_jobs_did(self):
        with tempfile.TemporaryDirectory() as root:
            cwd = os.getcwd()
            os.chdir(root)
            try:
                typed = Path("target/compat-repos/radash") / ci_corpus.RADASH_TYPED_TEST
                typed.parent.mkdir(parents=True)
                typed.write_text("import { assert } from 'chai'\nassert(1)\n")
                ci_corpus.prepare("radash")
                self.assertEqual(typed.read_text().splitlines()[1], ci_corpus.RADASH_IMPORT)
                core = Path("target/compat-repos/date-fns/pkgs/core/src")
                for index in range(ci_corpus.DATE_FNS_TZ_SPECS):
                    spec = core / f"tz{index}" / "test.ts"
                    spec.parent.mkdir(parents=True)
                    spec.write_text("import { TZDate } from '@date-fns/tz'\n")
                (core / "plain").mkdir()
                (core / "plain" / "test.ts").write_text("import { x } from '../x'\n")
                ci_corpus.prepare("date-fns")
                self.assertEqual([p.parent.name for p in core.rglob("test.ts")], ["plain"])
                (core / "tz0").mkdir(exist_ok=True)
                (core / "tz0" / "test.ts").write_text("'@date-fns/utc'\n")
                with self.assertRaises(SystemExit):
                    ci_corpus.prepare("date-fns")
            finally:
                os.chdir(cwd)


class ParityManifest(unittest.TestCase):
    """`parity_manifest.py`."""

    HEADER = f"# smelt-parity-manifest crate-v1 harness:{'a' * 64} rustc:{'b' * 64}"

    def shard(self, *keys, header=HEADER):
        return "\n".join([header, *(key * 64 for key in keys)]) + "\n"

    def test_shards_merge_sorted_and_once(self):
        text, prefix = parity_manifest.merge({"1": self.shard("c", "a"), "2": self.shard("b", "a")})
        self.assertEqual(text, self.shard("a", "b", "c"))
        self.assertEqual(prefix, f"parity-manifest-crate-v1-{'b' * 16}-")

    def test_a_shard_that_proves_nothing_stops_the_merge(self):
        other = self.shard("a", header=self.HEADER.replace("bb", "cc"))
        for bad in ("", self.shard(), other, self.shard("a") + "a" * 63 + "\n", "a" * 64 + "\n"):
            with self.subTest(bad=bad), self.assertRaises(SystemExit):
                parity_manifest.merge({"1": self.shard("a"), "2": bad})

    def test_the_prefix_follows_the_schema_and_the_compiler(self):
        source = 'const CRATE_CACHE_SCHEMA: &str = "crate-v1";\n'
        prefix = parity_manifest.current_prefix(source, b"rustc 1")
        self.assertTrue(prefix.startswith("parity-manifest-crate-v1-"))
        self.assertNotEqual(prefix, parity_manifest.current_prefix(source, b"rustc 2"))
        self.assertNotEqual(prefix, parity_manifest.current_prefix(source.replace("v1", "v2"), b"rustc 1"))
        with self.assertRaises(SystemExit):
            parity_manifest.current_prefix("", b"rustc 1")
        real = parity_manifest.KEY_SOURCE.read_text(encoding="utf-8")
        self.assertIn("-smelt-parity-crate-v", parity_manifest.current_prefix(real, b"rustc 1"))


class ParityPick(unittest.TestCase):
    """`parity_pick.py`."""

    def test_the_picked_tests_have_every_piece(self):
        lines = ["a::one 1 2", "a::two 2 3 4", "a::one 5", "a::none", "b::all_known", "b::same 3 4"]
        changed = ["a::none", "a::one", "a::two", "b::all_known", "b::same"]
        self.assertEqual(parity_pick.pick(lines, changed, []), (["a::one", "a::two"], [], []))
        self.assertEqual(parity_pick.pick(lines, changed, ["c::bad"])[0], ["c::bad", "a::one", "a::two"])
        self.assertEqual(parity_pick.pick([], [], []), ([], [], []))

    def test_every_test_with_an_edited_runtime_item_runs(self):
        lines = ["a::one runtime:1", "a::two runtime:1 2", "b::three runtime:1", "b::four 2"]
        changed = ["a::one", "a::two", "b::four", "b::three"]
        self.assertEqual(parity_pick.pick(lines, changed, []), (["a::two"], ["a::one", "b::three"], []))

    def test_a_program_that_passed_does_not_stand_for_the_others(self):
        """One program with the edited item passed, so the item is no new piece any more."""
        changed = ["a::held", "a::ran", "b::compiled", "b::compiled_and_ran"]
        ran = ["a::ran\trun or contain what changed", "b::compiled_and_ran\trun or contain what changed"]
        still = [
            "a::ran\trun or contain what changed",
            "b::compiled\thave no record that still holds",
            "b::compiled_and_ran\thave no record that still holds",
        ]
        self.assertEqual(
            parity_pick.pick(changed, changed, [], (ran, still)),
            (["b::compiled"], ["a::ran", "b::compiled_and_ran"], ["a::held"]),
        )
        self.assertEqual(
            parity_pick.pick(["a::ran 1"], changed, [], (ran, still)),
            (["a::ran"], ["b::compiled_and_ran"], ["a::held"]),
        )


class RuntimeNeeds(unittest.TestCase):
    """`check_runtime_needs.py`."""

    def test_what_earlier_runs_compiled_goes(self):
        """Or the folder grows by every combination there ever was, to tens of gigabytes."""
        with tempfile.TemporaryDirectory() as root:
            folder = Path(root)
            check_runtime_needs.prepare(folder)
            dependency = folder / "target/debug/build/serde/0a"
            old = [
                folder / "target/debug/build/runtime-needs/0b",
                folder / "target/debug/incremental/Date-1a",
                folder / "examples/Date",
            ]
            for one in [dependency, *old]:
                one.mkdir(parents=True)
            check_runtime_needs.prepare(folder)
            self.assertTrue(dependency.exists())
            self.assertEqual([one for one in old if one.exists()], [])
            (folder / "target/made-with").write_text("another compiler", encoding="utf-8")
            check_runtime_needs.prepare(folder)
            self.assertFalse(dependency.exists())


if __name__ == "__main__":
    unittest.main()
