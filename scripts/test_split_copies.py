"""Tests of the script that splits the copies rustc does not ask for."""

import unittest

import split_copies


def copy(before, inside="main"):
    """A copy of what `before` ends with."""
    return {"fn": inside, "file": "src/main.rs", "line": 1, "before": before, "after": ".clone();"}


def kept(name, why="UsedAgain", body="main"):
    """A copy the pass keeps."""
    return {"body": body, "variable": name, "witness": {"obstacle": why}}


def groups(left, asked=(), keeps=()):
    """The groups of the copies `left` of one program."""
    program = {"name": "p", "left": left, "asked": list(asked), "kept": list(keeps)}
    return dict(split_copies.split([program])[0])


class SplitCopies(unittest.TestCase):
    """The group each text belongs to."""

    def kind(self, before):
        ((_, kind),) = groups([copy(before)])
        return kind

    def test_places_are_told_by_their_text(self):
        self.assertEqual(self.kind("let smelt_capture_x = x"), "a closure's own copy of what it captures")
        self.assertEqual(self.kind("let run = run"), "a closure's own copy of what it captures")
        self.assertEqual(self.kind("take(point.name"), "a field held in the variable itself")
        self.assertEqual(self.kind("take(point.0.borrow().name"), "a field or an element behind a shared handle")
        self.assertEqual(self.kind("take((*point.0.name())"), "a field or an element behind a shared handle")
        self.assertEqual(self.kind("(|smelt_value| smelt_value"), "a name in a conversion or in the runtime")
        self.assertEqual(self.kind("take(((run)(1.0))"), "a value just made, or in brackets")

    def test_a_copy_is_the_pass_s_only_where_it_keeps_one_rustc_does_not_need(self):
        self.assertEqual(groups([copy("take(name")]), {("emitter", "a variable"): 1})
        self.assertEqual(groups([copy("take(user_name")], keeps=[kept("userName")]), {("pass", "UsedAgain"): 1})
        self.assertEqual(groups([copy("_smelt_tmp_4")], keeps=[kept("_4", "Captured")]), {("pass", "Captured"): 1})
        self.assertEqual(groups([copy("take(name")], [copy("f(name")], [kept("name")]), {("emitter", "a variable"): 1})
        self.assertEqual(groups([copy("take(name")], keeps=[kept("name", body="other")]), {("emitter", "a variable"): 1})

    def test_a_field_the_pass_copies_is_no_copy_of_the_variable(self):
        self.assertEqual(groups([copy("take(name")], keeps=[kept("name", "Container")]), {("emitter", "a variable"): 1})

    def test_the_same_text_in_two_programs_counts_once(self):
        one = {"name": "p", "left": [copy("take(_smelt_tmp_1")], "asked": [], "kept": []}
        two = {**one, "name": "q", "left": [copy("take(_smelt_tmp_22")]}
        counts, texts = split_copies.split([one, two])
        self.assertEqual(list(counts.values()), [2])
        self.assertEqual([len(found) for found in texts.values()], [1])


if __name__ == "__main__":
    unittest.main()
