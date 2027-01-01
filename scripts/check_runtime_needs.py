#!/usr/bin/env python3
"""Compiles the runtime that each need of a program brings alone.

A need that uses an item it does not require (`REQUIRES` in `runtime_demand.rs`) works in
every program that happens to have the item, and fails in the first that does not. Here
each need stands alone, with each set of facts a program can have
(`runtimes_by_need`). A combination that holds all the items of a smaller one, for each
item it has, is not compiled again.

    scripts/check_runtime_needs.py [need...]
    scripts/check_runtime_needs.py --since <runtime> --covering <functions>

The second compiles only what differs from another version of `smelt-runtime/src/runtime`
and the named functions, lines of `trait|type|name`; it writes those that no need has to
`target/runtime-needs/left`.

SMELT_BIN names a built `smelt`, SMELT_CARGO replaces `cargo`. All needs take minutes, so
no test does this. A unit test (`every_need_closes_to_a_self_contained_runtime`) looks for
the missing names in seconds; it cannot see a missing method or `impl`.
"""

import functools
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
from collections.abc import Callable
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


def smallest(
    combinations: dict[str, frozenset[str]],
    before: dict[str, frozenset[str]],
    asked: Callable[[str], list[str]],
) -> list[str]:
    """The combinations with an item, not in `before` or `asked`, no smaller one has.

    An item gone from a combination can be missed there, and nothing new shows it: those
    count too.
    """
    every = frozenset().union(*combinations.values())
    old = {
        item for item in frozenset().union(*before.values()) & every if not asked(item)
    }
    kept: dict[str, list[frozenset[str]]] = {}
    chosen = []
    for name, held in sorted(
        combinations.items(), key=lambda one: (len(one[1]), one[0])
    ):
        new = [
            item
            for item in held - old
            if not any(small <= held for small in kept.get(item, ()))
        ]
        for item in new:
            kept.setdefault(item, []).append(held)
        if new or before.get(name, held) - held:
            chosen.append(name)
    return chosen


def finder(functions: list[str]) -> Callable[[str], list[str]]:
    """What tells which of the `functions` an item has."""
    by_name: dict[str, list[tuple[str, str]]] = {}
    for line in functions:
        _, of_type, name = line.split("|")
        by_name.setdefault(name, []).append((of_type, line))

    def find(item: str) -> list[str]:
        declared = re.findall(r"\bfn (\w+)", item)
        return [
            line
            for name in declared
            for of_type, line in by_name.get(name, ())
            if re.search(rf"\b{of_type}\b", item)
        ]

    return functools.cache(find)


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


def prepare(folder: Path) -> None:
    """Writes the crate, and drops what earlier runs compiled but its dependencies.

    Cargo keeps what it compiled of every combination there ever was, and never drops it.
    """
    compiler = subprocess.run(
        ["rustc", "-vV"], check=True, stdout=subprocess.PIPE, text=True
    ).stdout
    made_with = folder / "target" / "made-with"
    stamp = manifest() + compiler
    if not made_with.exists() or made_with.read_text() != stamp:
        shutil.rmtree(folder / "target", ignore_errors=True)
    for old in list((folder / "target/debug").glob("**/runtime[-_]needs*")):
        shutil.rmtree(old, ignore_errors=True)
    shutil.rmtree(folder / "target/debug/incremental", ignore_errors=True)
    shutil.rmtree(folder / "examples", ignore_errors=True)
    for name in ("examples", "src", "target"):
        (folder / name).mkdir(parents=True, exist_ok=True)
    made_with.write_text(stamp)
    (folder / "src/lib.rs").write_text("")
    (folder / "Cargo.toml").write_text(manifest())


def render(smelt: str, name: str, runtime: str | None = None) -> dict[str, str]:
    """The combinations by name, of the sources in `runtime` if given."""
    folder = FOLDER / name
    shutil.rmtree(folder, ignore_errors=True)
    environment = {**os.environ, **({"SMELT_RUNTIME_DIR": runtime} if runtime else {})}
    subprocess.run(
        [smelt, "runtime-by-need", str(folder)], check=True, env=environment
    )
    return {path.stem: path.read_text() for path in sorted(folder.glob("*.rs"))}


def main() -> int:
    """Compiles them; the status says whether all do."""
    smelt = os.environ.get("SMELT_BIN") or str(ROOT / "target/debug/smelt")
    texts, before, asked = render(smelt, "all"), {}, []
    if sys.argv[1:2] == ["--since"]:
        before = render(smelt, "before", sys.argv[2])
        asked = Path(sys.argv[4]).read_text().splitlines()
    elif sys.argv[1:]:
        texts = {
            name: text
            for name, text in texts.items()
            if name.split("-")[0] in sys.argv[1:]
        }
    combinations = {name: items(text) for name, text in texts.items()}
    old = {name: items(text) for name, text in before.items()}
    find = finder(asked)
    chosen = smallest(combinations, old, find)
    compiled = frozenset().union(*(combinations[name] for name in chosen))
    has = {line for item in compiled for line in find(item)}
    left = [line + "\n" for line in asked if line not in has]
    (FOLDER / "left").write_text("".join(left))
    print(f"compiling {len(chosen)} of {len(texts)} combinations", flush=True)
    if not chosen:
        return 0

    prepare(FOLDER)
    for name in chosen:
        (FOLDER / "examples" / f"{name}.rs").write_text(texts[name] + "\nfn main() {}\n")
    cargo = shlex.split(os.environ.get("SMELT_CARGO") or "cargo")
    command = [*cargo, "check", "--examples", "--keep-going", "--message-format=json"]
    done = subprocess.run(
        command,
        cwd=FOLDER,
        env={
            **os.environ,
            "RUSTFLAGS": "-Awarnings",
            "CARGO_TARGET_DIR": str(FOLDER / "target"),
            "CARGO_INCREMENTAL": "0",
            "CARGO_PROFILE_DEV_DEBUG": "0",
        },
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
