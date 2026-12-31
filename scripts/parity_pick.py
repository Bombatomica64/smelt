#!/usr/bin/env python3
"""Pick the changed parity tests that show everything an edit changed.

Reads the file SMELT_PARITY_NEW_PIECES names (crates/smelt-transpiler/tests/common/
parity_cache.rs): a line for each generated program, with its test and the pieces of
it that no program that passed had. Prints tests that together have every piece, the
one with the most pieces not yet covered first.

A test that holds an edited item of the runtime need not run the line that changed, so
no few of them stand for the others: after an empty line come all the others that hold
one.
"""

from __future__ import annotations

import sys
from collections import defaultdict
from pathlib import Path


def pick(lines: list[str]) -> tuple[list[str], list[str]]:
    """Of `test piece piece...` lines, the tests to run first and those to run after."""
    pieces: defaultdict[str, set[str]] = defaultdict(set)
    for line in lines:
        test, *new = line.split()
        pieces[test].update(new)
    runtime = {test for test, new in pieces.items() if any(p.startswith("runtime:") for p in new)}
    left: set[str] = set()
    for new_pieces in pieces.values():
        left |= new_pieces
    picked: list[str] = []
    while left:
        best = max(sorted(pieces), key=lambda test: len(pieces[test] & left))
        left -= pieces.pop(best)
        picked.append(best)
    return picked, sorted(runtime.difference(picked))


if __name__ == "__main__":
    first, after = pick(Path(sys.argv[1]).read_text(encoding="utf-8").splitlines())
    print("\n".join([*first, "", *after]))
