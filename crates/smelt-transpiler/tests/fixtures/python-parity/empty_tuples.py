"""The empty tuple is a tuple of its own, and no `None`."""

from __future__ import annotations

import json


def nothing() -> tuple[()]:
    return ()


def pair_or_nothing(full: bool) -> tuple[()] | tuple[int, int]:
    if full:
        return (1, 2)
    return ()


def one_or_none(kind: int) -> tuple[()] | int | None:
    if kind == 0:
        return ()
    if kind == 1:
        return 7
    return None


print(nothing(), len(nothing()), nothing() == ())
print(pair_or_nothing(False), pair_or_nothing(True))
for kind in range(3):
    value = one_or_none(kind)
    print(value, value is None, isinstance(value, tuple))
    if value == ():
        print("empty")
nested = (1, (), "x")
print(nested, nested[1], [()], {"a": ()}, {(): 1})
print(json.dumps([(), (1, 2)]), json.dumps(()))
held: object = nested
print(held, held == (1, (), "x"), [held])
nothings: list[tuple[()]] = [(), ()]
print(nothings, nothings.count(()), () in nothings)
stored: object = nothings
print(stored)
print(f"{()} {str(())} {bool(())}")


class Row:
    def __init__(self, n: int) -> None:
        self.n = n

    def __repr__(self) -> str:
        return f"Row({self.n})"


rows: list[object] = [(1, 2), (), ("x", 2.5), Row(3)]
print(rows, len(rows))
empty: object = ()
print(empty, isinstance(empty, tuple), empty is None, empty == ())


def size(value: str | list[int] | tuple[int, int]) -> int:
    return len(value)


print(size("abc"), size([1]), size((1, 2)))
