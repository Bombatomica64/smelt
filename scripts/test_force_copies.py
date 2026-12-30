"""Tests of the script that asks rustc which copies a crate needs."""

import tempfile
import unittest
from pathlib import Path

import force_copies

SOURCE = b"""fn first(a: &Text) -> Text {
    take(a.clone(), b.name.clone())
}
fn second(c: Text) {
    let run = move || {
        take(c.clone())
    };
}
"""


def error(start, end, text="", label=None):
    """An error rustc reports at a range of the file."""
    return {"message": text, "spans": [{"file_name": "src/lib.rs", "byte_start": start, "byte_end": end, "label": label}]}


class ForceCopies(unittest.TestCase):
    """The copies that are taken out, and those an error puts back."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.crate = Path(folder.name)
        (self.crate / "src").mkdir()
        self.file = self.crate / "src" / "lib.rs"
        self.file.write_bytes(SOURCE)

    def copies(self, is_wanted=lambda text, at: True):
        return force_copies.Copies(self.crate, is_wanted)

    def blamed(self, copies, message):
        places = copies.write(self.crate)
        return force_copies.blamed(message, places, lambda name: (self.crate / name).read_bytes())

    def test_every_copy_is_taken_out(self):
        copies = self.copies()
        copies.write(self.crate)
        self.assertEqual(self.file.read_bytes(), SOURCE.replace(b".clone()", b""))

    def test_a_copy_that_is_put_back_is_written_again(self):
        copies = self.copies()
        copies.out -= {1}
        copies.write(self.crate)
        self.assertIn(b"take(a, b.name.clone())", self.file.read_bytes())

    def test_only_variables(self):
        copies = self.copies(force_copies.is_name)
        copies.write(self.crate)
        self.assertIn(b"take(a, b.name.clone())", self.file.read_bytes())

    def test_the_reason_is_what_the_error_says(self):
        moved = {**error(0, 1, "use of moved value: `c`", "value moved here, in previous iteration of loop"), "code": {"code": "E0382"}}
        self.assertEqual(force_copies.reason(moved), "E0382 loop")
        captured = {**error(0, 1, "cannot move out of `c`, a captured variable in an `Fn` closure"), "code": {"code": "E0507"}}
        self.assertEqual(force_copies.reason(captured), "E0507 captured variable in an `Fn` closure")
        self.assertEqual(force_copies.reason(error(0, 1, "lifetime may not live long enough")), "lifetime may not live long enough")

    def test_an_error_puts_back_the_copy_at_its_place(self):
        copies = self.copies()
        at = SOURCE.replace(b".clone()", b"").index(b"b.name")
        self.assertEqual(self.blamed(copies, error(at, at + len(b"b.name"))), {1})

    def test_an_error_beside_the_copies_puts_back_those_of_its_line(self):
        copies = self.copies()
        at = SOURCE.replace(b".clone()", b"").index(b"take")
        self.assertEqual(self.blamed(copies, error(at, at + 1)), {0, 1})

    def test_an_error_that_names_a_closure_puts_back_the_copies_inside_it(self):
        copies = self.copies()
        end = len(SOURCE.replace(b".clone()", b"")) - 1
        message = error(end, end, "`{closure@src/lib.rs:5:15: 5:22}` can be called once")
        self.assertEqual(self.blamed(copies, message), {2})

    def test_an_error_puts_back_the_nearest_copies(self):
        self.assertEqual(self.blamed(self.copies(), error(0, 2)), {0, 1})

    def test_an_error_may_name_the_standard_library_too(self):
        copies = self.copies()
        message = error(0, 2)
        message["spans"] = [{"file_name": "/rustc/core/src/option.rs", "byte_start": 1, "byte_end": 2}, *message["spans"]]
        self.assertEqual(self.blamed(copies, message), {0, 1})

    def test_an_error_no_copy_explains(self):
        copies = self.copies()
        copies.out = set()
        self.assertEqual(self.blamed(copies, error(0, 2)), set())


if __name__ == "__main__":
    unittest.main()
