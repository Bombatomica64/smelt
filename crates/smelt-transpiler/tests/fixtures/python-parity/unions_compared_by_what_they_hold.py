"""Two values of a union are equal when what they hold is."""

from dataclasses import dataclass


@dataclass
class P:
    n: int


class Q:
    pass


def held_values() -> None:
    a: list[int | set[str]] = [{"p", "q"}, 1]
    b: list[int | set[str]] = [{"q", "p"}, 1]
    print(a == b, a[0] == b[0], a[1] == b[1], a[0] == a[1])
    c: dict[str, int | dict[str, int]] = {"k": {"x": 1, "y": 2}}
    d: dict[str, int | dict[str, int]] = {"k": {"y": 2, "x": 1}}
    print(c == d, a in [b], a != b)
    e: list[int | float] = [2**60 + 1, 1]
    f: list[int | float] = [2**60, 1.0]
    g: list[int | float] = [2**60 + 1, 1.0]
    print(e == f, e == g)
    h: list[P | int] = [P(1), 2]
    i: list[P | int] = [P(1), 2]
    print(h == i, h.index(P(1)), P(1) in h, h.count(2))
    q = Q()
    j: list[Q | int] = [q, 2]
    k: list[Q | int] = [q, 2]
    m: list[Q | int] = [Q(), 2]
    print(j == k, j == m)
    n: list[bool | int | str] = [True, 1, "1"]
    o: list[bool | int | str] = [1, True, "1"]
    print(n == o, n.index("1"))
    r: tuple[int | str, set[int | str]] = (1, {1, "a"})
    s: tuple[int | str, set[int | str]] = (1, {"a", 1})
    print(r == s)
    t: list[list[int] | list[float]] = [[1], [2.5]]
    u: list[list[int] | list[float]] = [[1.0], [2.5]]
    print(t == u)
    w: set[int | str] | None = {1, "a"}
    x: set[int | str] | None = {"a", 1}
    print(w == x, [w] == [x])


held_values()
