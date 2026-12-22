"""A union with a type parameter, inside what a generic function returns."""

from typing import TypeVar

T = TypeVar("T")
A = TypeVar("A")
B = TypeVar("B")


class Tag:
    def __init__(self, name: str) -> None:
        self.name = name


def grown(value: T, count: int) -> list[T | int]:
    out: list[T | int] = [value, count]
    return out


def table(key: str, value: T, count: int) -> dict[str, T | int]:
    return {key: value, key + "n": count}


def beside(value: T, count: int) -> tuple[T, T | int]:
    return (value, count)


def layered(value: T, count: int) -> list[list[T | int]]:
    return [[value, count], [count, value]]


def maybe(value: T, count: int, keep: bool) -> list[T | int] | None:
    if keep:
        return [value, count]
    return None


def gaps(value: T, count: int) -> list[T | int | None]:
    return [value, None, count]


def either(a: A, b: B) -> list[A | B]:
    return [a, b]


def through(value: T, count: int) -> list[T | int]:
    return grown(value, count)


def turned(a: A, b: B) -> list[A | B]:
    return either(b, a)


def wrapped(value: T) -> list[list[T] | int]:
    return grown([value], 1)


def last(value: T, count: int) -> T | int:
    return grown(value, count)[0]


def bare(a: A, b: B, first: bool) -> A | B:
    if first:
        return a
    return b


def keyed(a: A, b: B) -> dict[str, A | B]:
    return {"a": a, "b": b}


def turned_keyed(a: A, b: B) -> dict[str, A | B]:
    return keyed(b, a)


def turned_pair(a: A, b: B) -> tuple[list[A | B], int]:
    return (either(b, a), 1)


def turned_bare(a: A, b: B, first: bool) -> A | B:
    return bare(b, a, first)


def doubled(value: T) -> list[T]:
    return [value, value]


def regrown(value: T, count: int) -> list[T | int]:
    return doubled(last(value, count))


def rebeside(value: T, count: int) -> tuple[T | int, T | int]:
    return beside(last(value, count), count)


def nested(value: T, count: int) -> list[tuple[T, T | int]]:
    return [beside(value, count)]


def renested(value: T, count: int) -> list[tuple[T | int, T | int]]:
    return nested(last(value, count), count)


print(grown(2.5, 3), grown(3.0, 4), grown("s", 1), grown(7, 8), grown(True, 1))
print(regrown(2.5, 3), rebeside(2.5, 3), rebeside("s", 1), renested(3.0, 4))
print(table("a", 2.5, 3), table("b", "x", 4))
print(beside(2.5, 3), beside(3.0, 4), beside("s", 1))
print(layered(2.5, 3), layered("s", 1))
print(maybe(2.5, 3, True), maybe(2.5, 3, False))
print(gaps(2.5, 3), gaps(3.0, 3))
print(either(1, 2.5), either(2.0, 1), either("s", 3.0))
print(through(2.5, 3), turned(3.0, 1), turned("s", 2.0))
print(wrapped(2.5), wrapped(3.0))
print(last(2.5, 3), last(3.0, 3), last("s", 3))


def mixed(x: int | float) -> None:
    print(grown(x, 3), beside(x, 1), grown([x], 2))


mixed(2.5)
mixed(3.0)
mixed(4)


def absent(x: int | None, y: int | float | None, z: float | None) -> None:
    print(grown(x, 3), grown(y, 3), grown(z, 3))
    print(gaps(x, 3), gaps(y, 3), gaps(z, 3))


absent(1, 2.5, 3.0)
absent(None, None, None)
absent(4, 5, None)


def identity() -> None:
    tag = Tag("a")
    tags = grown(tag, 1)
    head = tags[0]
    print(head is tag, isinstance(head, Tag))
    rows = [grown(n, 1) for n in [1.0, 2.5]]
    print(rows)
    total: list[float | int] = grown(1.5, 2)
    print(total)


identity()
print(turned(3.0, 1), turned("s", 2.0), turned(1, "s"))
print(turned_keyed(3.0, 1), turned_pair("s", 2.0))
print(turned_bare(3.0, 1, True), turned_bare(3.0, 1, False), turned_bare("s", 2.0, True))
