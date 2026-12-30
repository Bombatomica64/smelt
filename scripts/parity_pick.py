#!/usr/bin/env python3
"""Pick the few changed parity tests that show everything an edit changed.

Reads the file SMELT_PARITY_NEW_PIECES names (crates/smelt-transpiler/tests/common/
parity_cache.rs): a line for each generated program, with its test and the pieces of
it that no program that passed had. Prints tests that together have every piece, the
one with the most pieces not yet covered first.
"""

from __future__ import annotations

import sys
from collections import defaultdict
from pathlib import Path


def pick(lines: list[str]) -> list[str]:
    """The tests to run, of `test piece piece...` lines, in order."""
    pieces: defaultdict[str, set[str]] = defaultdict(set)
    for line in lines:
        test, *new = line.split()
        pieces[test].update(new)
    left: set[str] = set()
    for new_pieces in pieces.values():
        left |= new_pieces
    picked: list[str] = []
    while left:
        best = max(sorted(pieces), key=lambda test: len(pieces[test] & left))
        left -= pieces.pop(best)
        picked.append(best)
    return picked


if __name__ == "__main__":
    print("\n".join(pick(Path(sys.argv[1]).read_text(encoding="utf-8").splitlines())))
