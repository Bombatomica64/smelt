"""Tests of the store of generated programs: each change to what rustc reads compiles."""

import contextlib
import json
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import kept_programs

WRAPPER = Path(__file__).parents[1] / ".github/actions/sccache/rustc-wrapper.sh"
MANIFEST = '[package]\nname = "{name}"\nversion = "{version}"\nedition = "2024"\n'
#: As serde's: the library includes a file that its build script wrote.
BUILD_SCRIPT = """fn main() {
    let out = std::env::var("OUT_DIR").unwrap();
    std::fs::write(format!("{out}/made.rs"), "pub const MADE: u32 = 1;").unwrap();
    println!("cargo:rerun-if-changed=build.rs");
}
"""
LIBRARY = """mod made { include!(concat!(env!("OUT_DIR"), "/made.rs")); }
pub fn made() -> u32 { made::MADE }
"""
PROGRAM = """fn main() { println!("{} {}", library::made(), 7); }
"""


class KeptPrograms(unittest.TestCase):
    """Builds one small program with Cargo through the wrapper CI uses."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name).resolve()
        self.store = self.root / "store"
        self.env = {"ImageOS": "test", "ImageVersion": "1"}
        wrapper = self.root / "wrapper"
        wrapper.write_text(f"#!/bin/bash\nsccache=env kept={kept_programs.__file__}\n{WRAPPER.read_text()}")
        wrapper.chmod(0o755)
        self.builds = 0
        self.write("library/Cargo.toml", MANIFEST.format(name="library", version="1.0.0"))
        self.write("library/build.rs", BUILD_SCRIPT)
        self.write("library/src/lib.rs", LIBRARY)
        self.assertEqual(self.build(), ("1 7", "kept"))

    def write(self, path, text):
        (self.root / path).parent.mkdir(parents=True, exist_ok=True)
        (self.root / path).write_text(text)

    def build(self, program=PROGRAM, files=(), flags=""):
        """What the program prints, and what the store did, in a new folder and build slot."""
        self.builds += 1
        crate = self.root / f"crate{'x' * self.builds}"
        manifest = MANIFEST.format(name="program", version="0.1.0")
        for name, text in [("Cargo.toml", f'{manifest}[workspace]\n[dependencies]\nlibrary = {{ path = "../library" }}\n'),
                           ("src/main.rs", program), *files]:
            self.write(f"{crate.name}/{name}", text)
        env = {name: text for name, text in os.environ.items() if name not in kept_programs.IMAGE_VARS}
        env |= {"RUSTC_WRAPPER": str(self.root / "wrapper"), "SMELT_KEPT_PROGRAMS": str(self.store),
                "CARGO_BUILD_BUILD_DIR": str(self.root / f"slot{self.builds}"), "RUSTFLAGS": flags,
                "CARGO_TARGET_DIR": str(crate / "target"), "CARGO_INCREMENTAL": "0",
                "CARGO_PROFILE_DEV_DEBUG": "0", **self.env}
        before = len(self.log())
        done = subprocess.run(["cargo", "run", "--quiet", "--offline"], cwd=crate, env=env, text=True,
                              capture_output=True, check=False)
        self.assertEqual(done.returncode, 0, done.stderr)
        return done.stdout.strip(), " ".join(line.split(":")[0].split()[0] for line in self.log()[before:])

    def log(self):
        path = self.store / "log"
        return path.read_text().splitlines() if path.exists() else []

    def entry(self):
        (key,) = kept_programs.entries(self.store)
        return self.store / key

    def test_an_equal_program_is_reused_in_another_folder_and_slot(self):
        self.assertEqual(self.build(), ("1 7", "reused"))

    def test_a_changed_source_is_compiled(self):
        self.assertEqual(self.build(PROGRAM.replace("7", "8")), ("1 8", "kept"))

    def test_a_changed_module_is_compiled(self):
        program = "mod part;\nfn main() { println!(\"{}\", part::N + library::made()); }\n"
        for number in (1, 2):
            files = [("src/part.rs", f"pub const N: u32 = {number};\n")]
            self.assertEqual(self.build(program, files), (str(number + 1), "kept"))

    def test_an_included_file_is_compiled_again_when_it_changes(self):
        program = 'fn main() { println!("{}{}", include_str!("text"), library::made()); }\n'
        for text in "ab":
            self.assertEqual(self.build(program, [("src/text", text)]), (f"{text}1", "kept"))

    def test_a_changed_dependency_is_compiled(self):
        self.write("library/src/lib.rs", LIBRARY.replace("made::MADE", "made::MADE + 1"))
        self.assertEqual(self.build(), ("2 7", "kept"))

    def test_another_version_of_a_dependency_is_compiled(self):
        self.write("library/Cargo.toml", MANIFEST.format(name="library", version="1.0.1"))
        self.assertEqual(self.build(), ("1 7", "kept"))

    def test_other_output_of_a_build_script_is_compiled(self):
        self.write("library/build.rs", BUILD_SCRIPT.replace("u32 = 1", "u32 = 5"))
        self.assertEqual(self.build(), ("5 7", "kept"))

    def test_another_flag_is_compiled(self):
        self.assertEqual(self.build(flags="-Coverflow-checks=no"), ("1 7", "kept"))
        self.assertEqual(self.build(flags="-Ctarget-cpu=native"), ("1 7", "kept"))

    def test_another_image_is_compiled(self):
        self.env["ImageVersion"] = "2"
        self.assertEqual(self.build(), ("1 7", "kept"))

    def test_what_the_key_cannot_hold_is_never_kept(self):
        folder = 'fn main() { let _ = library::made(); println!("{}", env!("CARGO_MANIFEST_DIR").len() > 1); }\n'
        outside = 'fn main() { println!("{}{}", include_str!("../text"), library::made()); }\n'
        scripted = [("build.rs", "fn main() {}\n")]
        for _ in range(2):
            self.assertEqual(self.build(folder), ("true", "compiled"))
            self.assertEqual(self.build(outside, [("text", "a")]), ("a1", "compiled"))
            self.assertEqual(self.build(files=scripted), ("1 7", "compiled"))
        del self.env["ImageVersion"]
        self.assertEqual(self.build(), ("1 7", "compiled"))

    def test_a_damaged_entry_is_compiled_and_replaced(self):
        for part in (*kept_programs.PARTS, "seal"):
            whole = (self.entry() / part).read_bytes()
            (self.entry() / part).write_bytes(whole[:-1] + bytes([whole[-1] ^ 1]))
            self.assertEqual(self.build(), ("1 7", "damaged kept"), part)
            self.assertEqual(self.build(), ("1 7", "reused"), part)
            (self.entry() / part).unlink()
            self.assertEqual(self.build(), ("1 7", "kept"), part)

    def test_an_entry_under_another_key_is_compiled(self):
        right = self.entry()
        self.build(PROGRAM.replace("7", "8"))
        (wrong,) = {*kept_programs.entries(self.store)} - {right.name}
        shutil.rmtree(right)
        (self.store / wrong).rename(right)
        self.assertEqual(self.build(), ("1 7", "damaged kept"))

    def test_only_what_the_program_prints_tells_a_wrong_program_sealed_as_right(self):
        """The store cannot see this one; the comparison with Node or Python does."""
        right = self.entry()
        self.build(PROGRAM.replace("7", "8"))
        (wrong,) = {*kept_programs.entries(self.store)} - {right.name}
        kept_programs.save(self.store, right.name, kept_programs.load(self.store, wrong))
        self.assertEqual(self.build(), ("1 8", "reused"))

    def test_times_of_files_decide_nothing(self):
        for path in self.entry().iterdir():
            os.utime(path, (4e9, 4e9))
        self.assertEqual(self.build(PROGRAM.replace("7", "8")), ("1 8", "kept"))
        self.assertEqual(self.build(), ("1 7", "reused"))

    def test_only_what_was_used_is_packed(self):
        self.build(PROGRAM.replace("7", "8"))
        self.assertEqual(len(kept_programs.used(self.store)), 2)
        (self.store / "log").unlink()
        self.assertEqual(self.build(), ("1 7", "reused"))
        packed = self.root / "programs.tar.zst"
        with mock.patch.dict(os.environ, {kept_programs.STORE_VAR: str(self.store)}), \
                mock.patch("sys.argv", ["", "pack", str(packed)]):
            kept_programs.main()
        shutil.rmtree(self.store)
        self.store.mkdir()
        kept_programs.unpack(self.store, packed)
        self.assertEqual(self.build(), ("1 7", "reused"))
        packed.write_bytes(packed.read_bytes()[:-4000])
        shutil.rmtree(self.store)
        self.store.mkdir()
        with contextlib.suppress(subprocess.SubprocessError):
            kept_programs.unpack(self.store, packed)
            self.fail("half an archive unpacked")
        self.assertEqual(self.build(), ("1 7", "kept"))


class Fetch(unittest.TestCase):
    """Only a push to main fills the store."""

    def test_runs_of_pull_requests_and_forks_are_passed_over(self):
        def run(number, event="push", branch="main", repository="o/r"):
            return {"id": number, "event": event, "head_branch": branch, "head_repository": {"full_name": repository}}

        runs = [run(1, event="pull_request"), run(2, branch="topic"), run(3, repository="fork/r"),
                run(4, event="workflow_dispatch"), run(5)]
        with mock.patch.object(kept_programs, "gh", return_value=json.dumps({"workflow_runs": runs})):
            self.assertEqual(list(kept_programs.main_runs("o/r")), [5])

    def test_a_failed_download_leaves_an_empty_store_and_no_error(self):
        with tempfile.TemporaryDirectory() as store, \
                mock.patch.dict(os.environ, {kept_programs.STORE_VAR: store, "GITHUB_REPOSITORY": "o/r"}), \
                mock.patch("sys.argv", ["", "fetch", "kept-programs-1"]), \
                mock.patch.object(kept_programs, "gh", side_effect=subprocess.CalledProcessError(1, "gh")), \
                contextlib.redirect_stdout(None):
            self.assertEqual(kept_programs.main(), 0)
            self.assertEqual(kept_programs.entries(Path(store)), [])


if __name__ == "__main__":
    unittest.main()
