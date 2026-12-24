"""A union with an `int` or a `bool` in a slot whose union declares `float`.

CPython keeps the object it is given, so it prints `3` where the generated
program prints `3.0`: `docs/python-differences.md`.
"""

from typing import Callable, TypeVar

T = TypeVar("T")


class Held:
    def __init__(self, a: float | str) -> None:
        self.a = a

    def show(self, x: float | str) -> None:
        print("member", x, self.a)


def show(x: float | str) -> None:
    print("argument", x)


def maybe(x: float | str | None) -> None:
    print("optional", x)


def whole(x: int | str) -> None:
    print("whole", x)


def apply(f: Callable[[float | str], None], v: int | str) -> None:
    f(v)


def first(a: T, b: T) -> T:
    return a


def union(v: int | str, none: bool) -> None:
    show(v)
    y: float | str = v
    print("variable", y)
    y = v
    items: list[float | str] = []
    items.append(v)
    items.insert(0, v)
    print("items", items, [y])
    held = Held(v)
    held.show(v)
    held.a = v
    d: dict[str, float | str] = {}
    d["k"] = v
    print("stored", held.a, d)
    maybe(v)
    maybe(None if none else v)
    apply(show, v)
    pair: tuple[float | str, int] = (v, 1)
    print("tuple", pair)


def flags(v: bool | str) -> None:
    show(v)
    whole(v)


class Reader:
    def __init__(self, v: int | str) -> None:
        self.v = v

    def read(self) -> float | str:
        return self.v


def give(v: int | str) -> float | str:
    return v


def give_maybe(v: int | str | None) -> float | str | None:
    return v


def plain(v: int) -> float | str:
    return v


def lits(v: int | str, w: int | str | None) -> None:
    items: list[float | str] = [v, "b", give(v)]
    d: dict[str, float | str | None] = {"a": v, "b": w}
    d["c"] = w
    pairs: list[tuple[float | str, int]] = [(v, 1)]
    nested: list[list[float | str]] = [[v]]
    more: list[float | str | None] = [w]
    comp: list[float | str] = [v for _ in range(2)]
    print(items, d, pairs, nested, more, comp)


def check(k: int, v: int | str) -> None:
    """An `int` past the range of a `float` raises from any of the slots."""
    items: list[float | str] = []
    try:
        if k == 0:
            maybe(v)
        if k == 1:
            items.append(v)
        if k == 2:
            Held(v)
        if k == 3:
            Held(1.5).show(v)
        if k == 4:
            apply(show, v)
        if k == 5:
            y: float | str = v
            print("kept", y == 0)
        print("no error", k)
    except OverflowError as error:
        print(k, error)


union(3, False)
union("a", True)
flags(True)
flags("b")
for case in range(6):
    check(case, 7)
    check(case, 10**400)
print(give(3), give("a"))
print(give_maybe(3), give_maybe(None), give_maybe("b"))
print(Reader(4).read(), Reader("c").read())
print(plain(5))
kept: list[float | str] = [give(1), plain(2)]
print(kept)
x: float | str = give(7)
print(x)
lits(3, None)
lits("a", 4)
