"""A place that takes a part of an unpacked value has a type of its own."""

from collections import deque
from collections.abc import Iterable
from dataclasses import dataclass

level: Iterable[int] = [1]


@dataclass
class Box:
    kids: Iterable[int]
    size: float
    name: str | None = None


def main() -> None:
    a, b = Box([1], 1.5), Box({2}, 2.5)
    a.kids, b.kids = b.kids, (7, 7)
    a.size, b.name = 3.5, "b"
    a.name, b.name = b.name, a.name
    print(a, b)
    rows: dict[str, Iterable[int]] = {"a": [1]}
    rows["b"], n = {2}, 3
    [rows["c"], rows["d"]] = [(4, 4), range(n)]
    print(rows)
    x: float = 1.5
    w: int | str = 1
    x, w = 2.5, "s"
    print(x, w)
    xs = [1, 2, 3]
    xs[0], xs[2] = xs[2], xs[0]
    xs[1:2], n = (5, 6), 9
    print(xs, n)
    q = deque([1, 2])
    q[0], q[1] = q[1], q[0]
    print(q)


def names() -> None:
    global level
    w: Iterable[int] = [1]
    n = 0
    print(w)
    w, n = (4, 4), 2
    print(w, n)
    k: list[int] | tuple[int, ...] | None = None
    k, n = (1, 2), 3
    print(k, n)
    k, n = [1], 4
    print(k, n)
    level, n = {3}, 2
    print(level, n)


main()
names()
print(level)
