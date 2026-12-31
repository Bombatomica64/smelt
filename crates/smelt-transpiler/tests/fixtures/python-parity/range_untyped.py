"""A `range` in sets, as a key and as a value of no static type."""

from typing import Any


def main() -> None:
    s = {range(1), range(0, 1), range(0)}
    s.add(range(5, 5))
    print(len(s), range(0, 1, 7) in s, range(3) in s)
    d: dict[range, int] = {}
    d[range(3)] = 1
    d[range(0, 3, 1)] = 2
    print(d)
    a: list[Any] = [range(3), "a", {range(2): 1}, {range(4)}]
    print(
        a,
        range(3) in a,
        a[0] == range(3),
        a[2][range(2)],
        range(4) in a[3],
        [1] == a[0],
    )
    f = frozenset([range(1), range(0, 1)])
    print(f, (range(1), 2) == (range(0, 1), 2), {(range(1), 2)} == {(range(0, 1), 2)})
    try:
        print(a[0][5])
    except IndexError as e:
        print(e)
    x: Any = range(10)
    print(
        x[-1],
        x[::3],
        x.index(4),
        x.count(2),
        x.count("a"),
        3.0 in x,
        "a" in x,
        max(x),
        sorted(x)[:2],
        list(reversed(x))[:2],
    )
    y = range(3)
    z = y
    w: Any = y
    v: Any = z
    print(
        y is z, w is v, w is range(3), isinstance(x, (int, range)), isinstance(a, range)
    )
    try:
        print(len(range(10**30)))
    except OverflowError as e:
        print("overflow", e)


main()

huge = range(10**30)
print(bool(huge), huge and "some")
while huge:
    huge = huge[:0]
print(huge)


def found(a: Any, *args: int) -> None:
    print(args in a, frozenset(args) in a, range(2) in a)


found([(1, 2), frozenset([1, 2]), range(2)], 1, 2)
found({(1, 2): 1}, 1, 2)
found({range(0, 2, 1), frozenset({2, 1})}, 1, 2)
