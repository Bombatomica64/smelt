"""Builtins that order the values of a type parameter."""

from typing import Protocol, Any


class Ordered(Protocol):
    def __lt__(self, other: Any, /) -> bool: ...


class Ver:
    def __init__(self, n: int) -> None:
        self.n = n

    def __lt__(self, other: "Ver") -> bool:
        return self.n < other.n


class Back(Ver):
    def __lt__(self, other: "Ver") -> bool:
        return self.n > other.n


def top[T: Ordered](xs: list[T]) -> T:
    return sorted(xs)[-1]


def small[T: Ordered](xs: list[T]) -> T:
    return min(xs)


def pick[T: Ordered](a: T, b: T) -> tuple[T, T]:
    return min(a, b), max(a, b)


def ranked[T: Ordered](xs: list[T]) -> list[T]:
    ys = list(xs)
    ys.sort(reverse=True)
    return ys


def unused[T: Ordered](xs: list[T]) -> list[T]:
    return sorted(xs, reverse=True)


def places[T: Ordered](xs: list[T]) -> list[int]:
    return sorted(range(len(xs)), key=lambda i: xs[i])


def place_of_least[T: Ordered](xs: list[T]) -> int:
    return min(range(len(xs)), key=lambda i: xs[i])


print(top([3, 1, 2]), top(["b", "a"]), top([1.5, 0.5]))
print(top([Ver(1), Ver(2)]).n, top([Back(1), Back(2)]).n)
print(small([3, 1, 2]), small(["b", "a"]), small([Ver(4), Ver(3)]).n)
print(pick(2, 1), pick("x", "y"))
v, w = pick(Back(1), Back(2))
print(v.n, w.n)
print(ranked([1, 3, 2]), [x.n for x in ranked([Ver(1), Ver(5)])], ranked([(1, "b"), (1, "a")]))
nan = float("nan")
print(small([nan, 1.0]), small([1.0, nan]))
try:
    empty: list[int] = []
    small(empty)
except ValueError as e:
    print(e)
print(places(["b", "c", "a"]), places([Back(1), Back(3), Back(2)]))
print(place_of_least([2.5, 0.5]), place_of_least([Ver(7), Ver(7), Ver(3)]))
