#!/usr/bin/env python3
"""Compiles the runtime that each need of a program brings alone.

A need that uses an item it does not require (`REQUIRES` in `runtime_demand.rs`) works in
every program that happens to have the item, and fails in the first that does not. Here
each need stands alone, with each set of facts a program can have
(`runtimes_by_need`). A combination that holds all the items of a smaller one, for each
item it has, is not compiled again.

    scripts/check_runtime_needs.py [need...]

SMELT_BIN names a built `smelt`, SMELT_CARGO replaces `cargo`. All needs take minutes, so
no test does this. A unit test (`every_need_closes_to_a_self_contained_runtime`) looks for
the missing names in seconds; it cannot see a missing method or `impl`.
"""

import json
import os
import re
import shlex
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FOLDER = ROOT / "target" / "runtime-needs"


def items(text: str) -> frozenset[str]:
    """The top-level items of a rendered runtime, each with its attributes."""
    code = "\n".join(
        line for line in text.splitlines() if not line.lstrip().startswith("//")
    )
    starts = re.split(r"\n(?=#|[A-Za-z])", code)
    found, attributes = set(), ""
    for part in starts:
        attributes += part + "\n"
        if not part.startswith("#"):
            found.add(attributes)
            attributes = ""
    return frozenset(found)


def smallest(combinations: dict[str, frozenset[str]]) -> list[str]:
    """The combinations with an item that no smaller one of theirs has."""
    kept: dict[str, list[frozenset[str]]] = {}
    chosen = []
    for name, held in sorted(
        combinations.items(), key=lambda one: (len(one[1]), one[0])
    ):
        new = [
            item
            for item in held
            if not any(small <= held for small in kept.get(item, ()))
        ]
        for item in new:
            kept.setdefault(item, []).append(held)
        if new:
            chosen.append(name)
    return chosen


def manifest() -> str:
    """A crate with everything the runtime can depend on."""
    text = (ROOT / "crates/smelt-runtime/Cargo.toml").read_text()
    table = re.split(r"\n\[", text.split("\n[dependencies]\n")[1])[0]
    lines = [
        line for line in table.splitlines() if not line.startswith("workspace-hack")
    ]
    dependencies = "\n".join(lines).replace(", optional = true", "")
    package = '[package]\nname = "runtime-needs"\nversion = "0.0.0"\nedition = "2024"\n'
    return f"{package}\n[workspace]\n\n[dependencies]\n{dependencies}\n"


def main() -> int:
    """Compiles them; the status says whether all do."""
    smelt = os.environ.get("SMELT_BIN") or str(ROOT / "target/debug/smelt")
    rendered, examples = FOLDER / "all", FOLDER / "examples"
    for old in (rendered, examples):
        shutil.rmtree(old, ignore_errors=True)
    subprocess.run([smelt, "runtime-by-need", str(rendered)], check=True)
    texts = {path.stem: path.read_text() for path in sorted(rendered.glob("*.rs"))}
    if sys.argv[1:]:
        texts = {
            name: text
            for name, text in texts.items()
            if name.split("-")[0] in sys.argv[1:]
        }
    chosen = smallest({name: items(text) for name, text in texts.items()})
    print(f"compiling {len(chosen)} of {len(texts)} combinations", flush=True)

    examples.mkdir(parents=True)
    (FOLDER / "src").mkdir(exist_ok=True)
    (FOLDER / "src/lib.rs").write_text("")
    (FOLDER / "Cargo.toml").write_text(manifest())
    for name in chosen:
        (examples / f"{name}.rs").write_text(texts[name] + "\nfn main() {}\n")
    cargo = shlex.split(os.environ.get("SMELT_CARGO") or "cargo")
    command = [*cargo, "check", "--examples", "--keep-going", "--message-format=json"]
    done = subprocess.run(
        command,
        cwd=FOLDER,
        env={**os.environ, "RUSTFLAGS": "-Awarnings"},
        stdout=subprocess.PIPE,
        text=True,
        check=False,
    )
    failures: dict[str, list[str]] = {}
    for line in done.stdout.splitlines():
        message = json.loads(line) if line.startswith("{") else {}
        said = message.get("message") or {}
        if said.get("level") == "error":
            failures.setdefault(message["target"]["name"], []).append(said["rendered"])
    for name, said in sorted(failures.items()):
        print(f"{name} does not compile:\n{said[0]}")
    print(f"{len(failures)} of {len(chosen)} do not compile")
    return 1 if failures or done.returncode else 0


if __name__ == "__main__":
    sys.exit(main())
