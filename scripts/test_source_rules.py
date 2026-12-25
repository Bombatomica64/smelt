#!/usr/bin/env python3
"""Unit tests for check_source_rules.py. Run: python3 -m unittest discover -s scripts"""

import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import check_source_rules as rules

ROOTS = {"smelt-specialize": "crates/smelt-specialize"}


class CorgiInputs(unittest.TestCase):
    """`corgi-inputs`."""

    def check(self, path, text, declared):
        """The violations for one source file."""
        return rules.corgi_input_violations({path: text}, ROOTS, {"smelt-specialize": declared})

    def test_a_declared_glob_covers_the_file(self):
        text = 'const G: &str = include_str!("../guest/node.js");'
        self.assertEqual(self.check("crates/smelt-specialize/src/node.rs", text, ["guest/**"]), [])

    def test_an_undeclared_file_is_reported_with_the_fix(self):
        text = 'const G: &str = include_str!("../guest/node.js");'
        found = self.check("crates/smelt-specialize/src/node.rs", text, [])
        self.assertEqual(len(found), 1)
        self.assertIn("node.rs:1", found[0])
        self.assertIn('smelt-specialize = ["guest/**"]', found[0])

    def test_a_rust_file_is_a_tracked_input_already(self):
        text = 'const S: &str = include_str!("runtime/value.rs");'
        self.assertEqual(self.check("crates/smelt-specialize/src/lib.rs", text, []), [])

    def test_a_test_only_read_is_not_a_compile_input(self):
        text = 'let s = include_str!("../../tests/fixtures/a.ts");'
        for path in (
            "crates/smelt-specialize/src/tests/a_tests.rs",
            "crates/smelt-specialize/tests/a.rs",
            "crates/smelt-specialize/src/a_tests.rs",
        ):
            self.assertEqual(self.check(path, text, []), [], path)

    def test_a_single_star_does_not_cross_directories(self):
        text = 'const G: &str = include_str!("../guest/deep/node.js");'
        self.assertEqual(len(self.check("crates/smelt-specialize/src/n.rs", text, ["guest/*"])), 1)


class BareErasure(unittest.TestCase):
    """`bare-erasure`."""

    TS = "crates/smelt-frontend-ts/src/lowering/stmt/a.rs"

    def test_a_bare_intern_is_reported_with_the_fix(self):
        text = "let t = self.ctx.krate.types.intern(Type::Unknown);"
        found = rules.bare_erasure_violations({self.TS: text})
        self.assertEqual(len(found), 1)
        self.assertIn("erase(ErasureReason::..)", found[0])

    def test_a_formatted_multiline_intern_is_still_found(self):
        text = "types.intern(\n    Type::Unknown,\n)"
        self.assertEqual(len(rules.bare_erasure_violations({self.TS: text})), 1)

    def test_the_python_spelling_is_found(self):
        path = "crates/smelt-frontend-py/src/lowering/call.rs"
        self.assertEqual(
            len(rules.bare_erasure_violations({path: "self.intern_type(Type::Unknown)"})), 1)

    def test_the_erasure_helper_may_name_it(self):
        for path in rules.ERASURE_HELPERS.values():
            self.assertEqual(
                rules.bare_erasure_violations({path: "self.intern_type(Type::Unknown)"}), [])

    def test_tests_and_other_crates_are_not_judged(self):
        text = "types.intern(Type::Unknown)"
        self.assertEqual(rules.bare_erasure_violations({
            "crates/smelt-frontend-ts/src/tests/a_tests.rs": text,
            "crates/smelt-mir/src/lower/mod.rs": text,
        }), [])


class AgentDocs(unittest.TestCase):
    """`agent-docs`."""

    def test_a_real_path_and_the_symlink_pass(self):
        found = rules.agent_doc_violations("see `docs/a.md`", "AGENTS.md", lambda path: True)
        self.assertEqual(found, [])

    def test_a_missing_path_is_reported_with_its_line(self):
        found = rules.agent_doc_violations("x\nsee `docs/gone.md`", "AGENTS.md", lambda p: False)
        self.assertEqual(len(found), 1)
        self.assertIn("AGENTS.md:2", found[0])

    def test_globs_and_placeholders_are_not_paths(self):
        text = "`blocker-logs/<name>.md` and `crates/*/src`"
        self.assertEqual(rules.agent_doc_violations(text, "AGENTS.md", lambda p: False), [])

    def test_a_copied_claude_md_is_reported(self):
        found = rules.agent_doc_violations("", None, lambda path: True)
        self.assertEqual(len(found), 1)
        self.assertIn("ln -sf AGENTS.md CLAUDE.md", found[0])


class AgentBudget(unittest.TestCase):
    """`agent-budget`."""

    def test_a_small_file_in_its_places_passes(self):
        tracked = ["AGENTS.md", "CLAUDE.md", "skills/x/SKILL.md", "docs/a.md"]
        self.assertEqual(rules.agent_budget_violations(rules.AGENTS_BUDGET_BYTES, tracked), [])

    def test_one_byte_over_is_reported_with_the_fix(self):
        found = rules.agent_budget_violations(rules.AGENTS_BUDGET_BYTES + 1, [])
        self.assertEqual(len(found), 1)
        self.assertIn("Turn the new rule into a check", found[0])

    def test_an_instruction_file_anywhere_else_is_reported(self):
        tracked = [
            "third_party/old/AGENTS.md",
            "crates/a/CLAUDE.md",
            "crates/a/skills/x/SKILL.md",
            ".cursorrules",
            ".cursor/rules/x.mdc",
        ]
        self.assertEqual(len(rules.agent_budget_violations(0, tracked)), len(tracked))


class DocLinks(unittest.TestCase):
    """`doc-links`."""

    def check(self, text, present=(), path="crates/a/src/lib.rs"):
        """The violations for one file, given which documents exist."""
        return rules.doc_link_violations({path: text}, lambda target: target in present)

    def test_a_link_to_a_deleted_document_is_reported_with_its_line(self):
        found = self.check("x\n//! See docs/design/gone.md for why.")
        self.assertEqual(len(found), 1)
        self.assertIn("lib.rs:2", found[0])

    def test_an_existing_document_passes(self):
        self.assertEqual(self.check("// docs/design/a.md", present={"docs/design/a.md"}), [])

    def test_a_citation_marked_as_history_passes(self):
        self.assertEqual(self.check("// `blocker-logs/old.md` (in git history)"), [])
        self.assertEqual(self.check("// blocker-logs/old.md (never committed)"), [])

    def test_a_placeholder_is_not_a_link(self):
        self.assertEqual(self.check("write blocker-logs/<name>.md"), [])


class BlockerReports(unittest.TestCase):
    """`blocker-report`."""

    def test_an_unlisted_report_is_reported(self):
        found = rules.blocker_report_violations(["blocker-logs/my-debug.md"], "| `other.md` |")
        self.assertEqual(len(found), 1)
        self.assertIn("my-debug.md", found[0])

    def test_listed_reports_baselines_and_the_index_pass(self):
        tracked = ["blocker-logs/a.md", "blocker-logs/README.md", "blocker-logs/b.json"]
        self.assertEqual(rules.blocker_report_violations(tracked, "| `a.md` | x |"), [])


class LibraryNames(unittest.TestCase):
    """`library-name`."""

    LOWERING = "crates/smelt-frontend-ts/src/lowering/call.rs"

    def check(self, text, path=LOWERING):
        """The violations for one file."""
        return rules.library_name_violations({path: text}, {"remeda", "lodash", "hono"})

    def test_a_rule_keyed_on_a_library_is_reported(self):
        for spelling in ('"remeda"', '"lodash/fp"', '"@hono/node-server"', '"@types/lodash"'):
            self.assertEqual(len(self.check(f"if module == {spelling} {{}}")), 1, spelling)

    def test_the_host_module_registry_may_name_packages(self):
        self.assertEqual(self.check('&["@hono/node-server"]', rules.HOST_MODULE_REGISTRY), [])

    def test_comments_and_tests_may_name_libraries(self):
        self.assertEqual(self.check('// as in "remeda"'), [])
        self.assertEqual(self.check('x\n#[cfg(test)]\nmod tests {\n    let a = "remeda";\n}'), [])
        self.assertEqual(self.check('"remeda"', "crates/a/src/tests/a_tests.rs"), [])

    def test_a_word_that_merely_contains_a_name_passes(self):
        self.assertEqual(self.check('"honor" "remedal"'), [])


class HandClones(unittest.TestCase):
    """`hand-clone`."""

    def check(self, text, path="crates/smelt-codegen-rust/src/emitter/list.rs"):
        """The violations for one file."""
        return rules.hand_clone_violations({path: text})

    def test_a_copy_spelled_on_an_operand_is_reported(self):
        for template in (
            '"f({}.clone())"',
            '"match ({value_text}).clone() {{ }}"',
            '"{value_text}.clone().x()"',
            'text.postfix(".clone().unwrap()")',
        ):
            self.assertEqual(len(self.check(template)), 1, template)

    def test_fields_calls_and_bindings_pass(self):
        for template in (
            '"{base_text}.{field}.clone()"',
            '"get(&{key_text}).clone()"',
            '"or_insert({default_text}).clone()"',
            '"let {name} = {name}.clone();"',
            '// `{value_text}.clone()`',
        ):
            self.assertEqual(self.check(template), [], template)

    def test_the_owner_of_the_copy_and_tests_pass(self):
        self.assertEqual(self.check('".clone()"', rules.CLONE_CALL), [])
        self.assertEqual(self.check('".clone()"', "crates/smelt-codegen-rust/src/tests/a.rs"), [])


if __name__ == "__main__":
    unittest.main()
