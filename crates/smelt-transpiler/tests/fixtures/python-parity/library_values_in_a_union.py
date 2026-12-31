"""`==` of two arms of a union that hold values of Python's library.

Two values of different kinds are never equal, whatever they hold.
"""

from collections import Counter, deque
from pathlib import Path

Row = range | tuple[int, ...] | list[int] | None
Held = frozenset[int] | tuple[int, ...] | deque[int]
Named = Path | range | bytes | str
Counted = Counter[str] | int


def same_row(one: Row, other: Row) -> bool:
    return one == other


def same_held(one: Held, other: Held) -> bool:
    return one == other


def same_named(one: Named, other: Named) -> bool:
    return one == other


def same_counted(one: Counted, other: Counted) -> bool:
    return one == other


def pairs(one: tuple[str, Row], other: tuple[str, Row]) -> bool:
    return one == other


print(same_row(range(2), (0, 1)), same_row((0, 1), [0, 1]), same_row([0, 1], range(2)))
print(same_row((0, 1), (0, 1)), same_row([0], [0]), same_row(range(0), None))
print(same_row(range(0, 3, 2), range(0, 4, 2)), same_row(range(3), range(4)))
print(same_held(frozenset({1, 2}), (1, 2)), same_held((1, 2), deque([1, 2])))
print(same_held(deque([1]), deque([1])), same_held(frozenset(), ()))
print(same_held(frozenset({1, 2}), frozenset({2, 1})), same_held((3,), (4,)))
print(same_named(Path("a"), "a"), same_named(b"a", "a"), same_named(range(1), b"\x00"))
print(same_named(Path("a"), Path("a")), same_named(b"a", b"a"), same_named(b"a", b"b"))
print(same_counted(Counter("aab"), 3), same_counted(Counter("aab"), Counter("aba")))
print(pairs(("a", range(2)), ("a", (0, 1))), pairs(("a", range(2)), ("a", range(0, 2))))

rows: list[Row] = [(0, 1), None, range(2)]
print(rows.index(range(0, 2)), rows.count([0, 1]), [0, 1] in rows, rows == list(rows))
