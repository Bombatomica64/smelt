#!/usr/bin/env python3
"""Pick the changed parity tests that show everything an edit changed.

    scripts/parity_pick.py <new pieces> <changed> <failed> [<concerned> <still concerned>]

<new pieces> is the file SMELT_PARITY_NEW_PIECES names (crates/smelt-transpiler/tests/
common/parity_cache.rs): a line for each generated program not known to pass, with its
test and the pieces of it that no program that passed had. <changed> lists the tests of
those programs and <failed> those that could not be looked up.

Prints tests, each after its group and a tab:

- `first`, to run first: together they have every new piece, the one with the most pieces
   not yet covered first.
- `after`, to run after those. A test that holds an edited item of the runtime need not run the
   line that changed, so no few of them stand for the others, and one that passed says
   nothing of them.
- `passes`, as before: those that hold an edited item and did not run it.

The last two files are what `runtime-edit pick` says of the changed tests. In the first,
by what each ran when last recorded; in the second, by those records whose program still
has the code it had then. Without them every test with a new runtime item is in `after`.
"""

from __future__ import annotations

import sys
from collections import defaultdict
from pathlib import Path

# How many to run of programs that changed and have no new piece.
FEW = 24


def covering(pieces: dict[str, set[str]]) -> list[str]:
    """Tests that together have every piece."""
    left: set[str] = set().union(*pieces.values())
    picked: list[str] = []
    while left:
        best = max(sorted(pieces), key=lambda test: len(pieces[test] & left))
        left -= pieces[best]
        picked.append(best)
    return picked


def pick(
    lines: list[str],
    changed: list[str],
    failed: list[str],
    concerned: tuple[list[str], list[str]] | None = None,
) -> tuple[list[str], list[str], list[str]]:
    """The tests to run first, those to run after and those that pass as before."""
    pieces: defaultdict[str, set[str]] = defaultdict(set)
    for line in lines:
        test, *new = line.split()
        pieces[test].update(new)
    first = list(dict.fromkeys([*failed, *covering(pieces)]))
    if concerned is None:
        ran = {test for test, new in pieces.items() if any(p.startswith("runtime:") for p in new)}
        known, other = set(), set(changed)
    else:
        ran = {line.split("\t")[0] for line in concerned[0]}
        reasons = dict(line.split("\t") for line in concerned[1])
        known = set(changed) - reasons.keys()
        other = {test for test, why in reasons.items() if why.startswith("have no record")}
    if not first:
        first = [test for test in changed if test in other and test not in ran][:FEW]
    rest = [test for test in changed if test not in first]
    passing = [test for test in rest if test in known]
    return first, [test for test in rest if test in ran and test not in known], passing


if __name__ == "__main__":
    new, changed, failed, *concerned = [
        Path(name).read_text(encoding="utf-8").splitlines() for name in sys.argv[1:]
    ]
    groups = pick(new, changed, failed, (concerned[0], concerned[1]) if concerned else None)
    for name, group in zip(("first", "after", "passes"), groups, strict=True):
        for test in group:
            print(name, test, sep="\t")
