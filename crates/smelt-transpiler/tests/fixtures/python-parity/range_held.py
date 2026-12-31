"""A `range` in fields, parameters, results, unions and containers, and what it answers."""

from collections.abc import Iterable, Sequence
from dataclasses import dataclass
from typing import Any


@dataclass
class Page:
    lines: range
    name: str = "p"


def total(xs: Sequence[int]) -> int:
    return sum(xs) + len(xs)


def each(xs: Iterable[int]) -> list[int]:
    return [x + 1 for x in xs]


def kind(x: Any) -> str:
    if isinstance(x, range):
        return f"range {x} {len(x)}"
    return f"other {isinstance(x, list)}"


def same[T](x: T) -> T:
    return x


def pick(x: range | list[int] | None) -> str:
    if x is None:
        return "none"
    if isinstance(x, range):
        return f"{x.start}..{x.stop}"
    return str(x)


def bounds(n: int, step: int) -> range:
    return range(0, n, step)


ROWS = range(1, 4)


def filled(r: range) -> bool:
    return True if r else False


def main() -> None:
    p = Page(range(3))
    print(p, p.lines, p == Page(range(0, 3)), [range(2), range(1, 5, 2)], (range(1),))
    print(total(range(4)), each(range(3)), total(p.lines), each(p.lines))
    print(
        kind(range(3)),
        kind([1]),
        same(range(5)),
        pick(range(2, 7)),
        pick([1]),
        pick(None),
    )
    print(
        ROWS, ROWS[0], [r for r in ROWS], 2 in ROWS, 9 not in ROWS, max(ROWS), sum(ROWS)
    )
    r = bounds(10, 3)
    print(
        r,
        len(r),
        r[::-1],
        r[1:],
        r[-2:],
        list(r[::2]),
        r[5:2],
        tuple(r),
        set(r) == {0, 3, 6, 9},
    )
    print(
        range(0) == range(5, 5),
        range(0, 3, 2) == range(0, 4, 2),
        range(3) == [0, 1, 2],
        range(3) != range(4),
    )
    print(
        r is r,
        range(3) is range(3),
        hash(range(3)) == hash(range(0, 3, 1)),
        {range(3): "x"}[range(3)],
    )
    print(
        10**12 in range(10**13),
        range(10**12)[-1],
        range(10**30),
        10**29 in range(10**30),
        2.0 in r,
        3.0 in r,
    )
    try:
        bounds(3, 0)
    except ValueError as e:
        print(e)
    try:
        print(r[9])
    except IndexError as e:
        print(e)
    try:
        r.index(4)
    except ValueError as e:
        print(e)
    print(
        range(True),
        bool(range(0)),
        "yes" if r else "no",
        r and 1,
        range(5).index(3),
        range(3).count(8),
        range(1, 9).step,
    )
    for i, x in enumerate(r):
        print(i, x, end=" ")
    for a, b in zip(r, reversed(r)):
        print(a, b, end=" ")
    print()
    it = iter(r)
    print(next(it), next(it), f"{r}", str(r), repr(r), "%s" % (r,))
    print(filled(range(10**15)), filled(range(5, 5)))
    first, *rest = r
    print(first, rest, [*r], sorted(r, reverse=True), list(map(str, r)))
    x: Any = range(2, 5)
    print(
        x,
        len(x),
        x[1],
        3 in x,
        list(x),
        x == range(2, 5),
        type(x).__name__,
        bool(x),
        x[1:],
    )
    for y in x:
        print(y, end=";")
    print(hash(range(3)), hash(range(0)), hash(range(4, 5)))


main()
