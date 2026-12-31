"""`*` in a list or set display makes a new list or set of the items."""

from typing import Iterable


def said(x: int) -> int:
    print("said", x)
    return x


def both(a: Iterable[str], b: Iterable[str]) -> set[str]:
    return {*a, *b}


def sets() -> None:
    t: tuple[int, ...] = (1, 2, 2)
    d: dict[int, str] = {3: "c"}
    k = d.keys()
    print({*t}, {*k}, sorted({*k, *t, said(9), said(0)}), {*(4, 5)})
    s: set[int | None] = {*t, None}
    print(len(s), None in s, {*t} == {2, 1})
    print(sorted(both("ab", ["b", "z"])))
    e: set[str] = {*[]}
    e.add("x")
    print(e, len({*d.values(), "q"}))
    f: set[float] = {*t}
    print(len(f))


def lists() -> None:
    t: tuple[int, ...] = (1, 2)
    d: dict[int, str] = {3: "c"}
    k = d.keys()
    v = d.values()
    i = d.items()
    print([*t], [*k], [*v], [*i])
    print([*t, 5], [0, *k], [*t, *k], [*k, *t])
    a = [*t]
    a.append(9)
    b = [*k]
    b.append(8)
    print(a, b, t, k)
    c: list[int] = [*t]
    c.append(7)
    print(c, t[:], t[1:])


def empty() -> None:
    t: tuple[str, ...] = ()
    f: frozenset[str] = frozenset()
    d: dict[str, int] = {}
    k = d.keys()
    print([*t], [*f], [*f, *t], [*k], [*d.items()], tuple(k), tuple(f))


sets()
lists()
empty()
