"""Runs the parity programs without the copies rustc does not ask for, and keeps what those copies are.

    scripts/forced_parity.py <smelt> [--shard 0/8] [--jobs 4] [--out FILE] [NAMES..]

Every program whose output is recorded in one file is generated, `scripts/force_copies.py` takes out the copies
that rustc does not ask for, and the program runs without them. A copy without which it prints something else
than Node is put back and named. `scripts/split_copies.py` reads the files this writes. A run over all the
programs takes about four hours of one processor, so it is no part of CI: run it in shards.
"""

import argparse
import concurrent.futures
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

import force_copies

FIXTURES = Path(__file__).parent.parent / "crates/smelt-transpiler/tests/fixtures/node-parity"
MANIFEST = """[project]
name = "node-parity"
version = "0.1.0"

[sources]
entries = ["src/main.ts"]

[output]
target = "./dist"
crate-name = "node_parity"
build = false
"""
# The clock of the recorded outputs, and builds that cost as little as they can.
SETTINGS = {
    "TZ": "America/Santiago",
    "PARITY_TZ": "America/Santiago",
    "CARGO_PROFILE_DEV_DEBUG": "0",
    "CARGO_BUILD_JOBS": "1",
    "CARGO_INCREMENTAL": "0",
    "RUSTFLAGS": "-Awarnings",
}
# More copies than this that change the output are one fault, not many.
MANY = 12


class Program:
    """One parity program: its crate, and what it has to print."""

    def __init__(self, name, smelt, folder):
        self.name, self.smelt, self.top = name, smelt, folder / "program"
        self.crate, self.target = self.top / "dist", folder / "target"
        self.wanted = (FIXTURES / f"{name}.stdout").read_text()

    def run(self, *command, **more):
        env = {**os.environ, "CARGO_TARGET_DIR": str(self.target)}
        return subprocess.run(command, capture_output=True, text=True, check=False, env=env, **more)

    def generate(self):
        """Writes the crate. What the pass says of its copies."""
        shutil.rmtree(self.top, ignore_errors=True)
        (self.top / "src").mkdir(parents=True)
        modules = FIXTURES / self.name
        if modules.is_dir():
            shutil.copytree(modules, self.top / "src", dirs_exist_ok=True)
        shutil.copy(FIXTURES / f"{self.name}.ts", self.top / "src/main.ts")
        # No import names a file of ambient declarations.
        ambient = sorted(modules.glob("*.d.ts"))
        entries = json.dumps(["src/main.ts", *(f"src/{path.name}" for path in ambient)])
        (self.top / "Smelt.toml").write_text(MANIFEST.replace('["src/main.ts"]', entries))
        made = self.run(str(self.smelt), "build", cwd=self.top)
        if made.returncode:
            raise RuntimeError(f"not generated: {made.stderr[-300:]}")
        report = self.run(str(self.smelt), "sharing-report", "Smelt.toml", cwd=self.top)
        return json.loads(report.stdout)["tried"][0]["kept"]

    def prints_the_same(self, copies, out):
        """Whether the program prints what Node does when `out` are taken out."""
        copies.out = set(out)
        copies.write(self.crate)
        if self.run("cargo", "build", "-q", cwd=self.crate).returncode:
            return False
        try:
            ran = self.run(str(self.target / "debug/node_parity"), cwd=self.crate, timeout=30)
        except subprocess.TimeoutExpired:
            return False
        return ran.returncode == 0 and ran.stdout == self.wanted


def place(copies, site):
    """Where a copy is, with the text around it."""
    name, at = copies.sites[site]
    text = copies.texts[name]
    inside = re.findall(rb"\bfn (\w+)", text[:at])
    return {
        "fn": inside[-1].decode() if inside else "",
        "file": name,
        "line": text.count(b"\n", 0, at) + 1,
        "before": text[max(0, at - 90) : at].decode(errors="replace").splitlines()[-1],
        "after": text[at : at + 60].decode(errors="replace").splitlines()[0],
    }


def needed(program, copies, left):
    """The copies of `left` without which the program prints something else."""
    good, found = list(left), []
    while good and not program.prints_the_same(copies, good):
        if len(found) >= MANY:
            raise RuntimeError(f"more than {MANY} copies change what it prints")
        low, high = 0, len(good)
        while high - low > 1:
            middle = (low + high) // 2
            if program.prints_the_same(copies, good[:middle]):
                low = middle
            else:
                high = middle
        found.append(good.pop(high - 1))
    return good, found


def check(program):
    """Takes the copies out of one program."""
    kept = program.generate()
    copies = force_copies.Copies(program.crate, lambda text, at: True)
    if not program.prints_the_same(copies, ()):
        raise RuntimeError("prints something else as it is")
    copies.out = set(range(len(copies.sites)))
    forced = program.top / "forced"
    shutil.copytree(program.crate, forced)
    force_copies.force(forced, copies, f"cargo check --message-format=json --target-dir {program.target}")
    left = sorted(copies.out)
    asked = [
        {**place(copies, site), "why": copies.why[site]}
        for site in range(len(copies.sites))
        if site not in copies.out
    ]
    good, changing = needed(program, copies, left)
    return {
        "copies": len(copies.sites),
        "left": [place(copies, site) for site in good],
        "changing": [place(copies, site) for site in changing],
        "asked": asked,
        "kept": kept,
    }


def checked(name, smelt, folder):
    """The result of one program, or why it has none."""
    try:
        return {"name": name, **check(Program(name, smelt, folder))}
    except (RuntimeError, SystemExit, KeyError, IndexError, ValueError) as error:
        return {"name": name, "skip": str(error)[:400]}


def main():
    """Runs the check on the programs of a shard."""
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("smelt", type=Path)
    parser.add_argument("names", nargs="*")
    parser.add_argument("--shard", default="0/1")
    parser.add_argument("--jobs", type=int, default=4)
    parser.add_argument("--out", type=Path, default=Path("forced.json"))
    parser.add_argument("--work", type=Path, default=Path.home() / "forced-parity")
    given = parser.parse_args()
    shard, shards = map(int, given.shard.split("/"))
    names = given.names or [
        path.stem for path in sorted(FIXTURES.glob("*.stdout")) if path.with_suffix(".ts").exists()
    ]
    names = names[shard::shards]
    results = []
    os.environ.update(SETTINGS)

    def work(slot):
        for name in names[slot :: given.jobs]:
            results.append(checked(name, given.smelt.resolve(), given.work / str(slot)))
            print(name, results[-1].get("skip", len(results[-1].get("left", []))), flush=True)

    with concurrent.futures.ThreadPoolExecutor(given.jobs) as pool:
        list(pool.map(work, range(given.jobs)))
    given.out.write_text(json.dumps(results))
    sys.exit(int(any(one.get("changing") for one in results)))


if __name__ == "__main__":
    main()
