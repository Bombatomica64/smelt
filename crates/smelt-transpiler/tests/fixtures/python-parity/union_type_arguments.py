from typing import TypeVar

T = TypeVar("T")
N = TypeVar("N", bound=float)


def same(a: T) -> T:
    return a


def pick(a: N, b: N) -> N:
    return b


def first(xs: list[T]) -> T:
    return xs[0]


def wrap(a: T) -> list[T]:
    return [a, a]


def keyed(a: T) -> dict[str, T]:
    return {"k": a}


def swap(a: T, b: T) -> tuple[T, T]:
    return (b, a)


def last(xs: list[T], start: T) -> T:
    out = start
    for x in xs:
        out = x
    return out


def distinct(a: T, b: T) -> set[T]:
    return {a, b}


def numbers(x: int | float) -> None:
    items: list[int | float] = [x, 1, 2.0]
    print(same(x), same(same(x)), pick(x, x))
    print(first(items), wrap(x), keyed(x), swap(x, items[1]), last(items, x))
    print(len(distinct(x, x)), len(distinct(x, items[1])))


def maybe(x: int | float | None) -> None:
    print(same(x))


def mixed(x: int | str | bool) -> None:
    print(same(x), wrap(x))


numbers(2.5)
numbers(3.0)
numbers(4)
maybe(3.0)
maybe(None)
mixed(1)
mixed("a")
mixed(True)
