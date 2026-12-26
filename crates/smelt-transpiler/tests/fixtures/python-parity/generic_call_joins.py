"""A generic call learns its type parameters from lambdas and from arguments that differ."""

from typing import Callable, TypeVar

T = TypeVar("T")
U = TypeVar("U")
V = TypeVar("V")


def check(value: T, pred: Callable[[T], bool]) -> bool:
    return pred(value)


def twice(value: T, step: Callable[[T], T]) -> T:
    return step(step(value))


def apply(function: Callable[[T], U], value: T) -> U:
    return function(value)


def chain(inner: Callable[[T], U], value: T, then: Callable[[U], V]) -> V:
    return then(inner(value))


def either(value: T, other: Callable[[], T]) -> list[T]:
    return [value, other()]


def first(items: list[T], pred: Callable[[T], bool] | None = None) -> T | None:
    if pred is None:
        return None
    return items[0]


def said(value: T) -> T:
    print("said", value)
    return value


# A lambda takes the types the other arguments give it, wherever it stands.
print(check(2, lambda n: n > 0), check("abc", lambda s: len(s) > 5))
print(check(pred=lambda n: n > 0, value=-1))
print(twice(2, lambda n: n + 1) + 1, twice("a", lambda s: s + "!").upper())
print(apply(lambda s: len(s), "abc") + 1)
print(chain(lambda n: n + 1, said(3), lambda n: str(n) + "!").upper())
print(first([1, 2], lambda n: n > 1), first(["a"]))
offset = 10
moved = twice(1, lambda n: n + offset)
print(moved, [apply(lambda n, i=i: n * i, 3) for i in range(3)])


def outer(value: U) -> U:
    # The caller's `U` is an answer, not the callee's own `U`.
    return apply(lambda q: apply(lambda r: r, q), value)


print(outer(4) + 1, outer("t").upper())

# What a lambda returns can widen what it receives.
half = twice(2, lambda n: n / 2)
print(half, either(1, lambda: "x"), either(1, lambda: 2.5), either(None, lambda: 3))


def pair(left: T, right: T) -> list[T]:
    return [left, right]


def three(a: T, b: T, c: T) -> tuple[T, T, T]:
    return (c, b, a)


class Dog:
    def name(self) -> str:
        return "dog"


class Cat:
    def name(self) -> str:
        return "cat"


def text(value: int | str) -> str:
    return "int " + str(value) if isinstance(value, int) else value


def shown(left: T, right: T, show: Callable[[T], str]) -> str:
    return show(left) + "+" + show(right)


# Arguments with no common type bind `T` to their union, in either order.
print(pair(1, "x"), pair("x", 1), pair(1, 2.5), pair(2.5, 1), pair(True, 2))
print(pair(1, None), pair(None, "a"), pair([1], ["x"]))
print([animal.name() for animal in pair(Dog(), Cat())])
print(shown(1, "x", text), shown("x", 1, text), shown(Dog(), Cat(), lambda a: a.name()))
some: int | str = "u"
maybe: int | None = None
print(three(1, "x", 2.5), three(1, some, 2.5), three(1, None, "s"), three(maybe, "a", 2.0))
print(three(2.5, None, 1), three(None, 3.0, 4), either(None, lambda: 3.0))


def arms() -> None:
    for value in pair(1, "x"):
        if isinstance(value, int):
            print(value + 1)
        else:
            print(value.upper())


arms()


def grown(value: T, count: int) -> list[T | int]:
    return pair(value, count)


print(grown("s", 1), grown(2, 3), grown(2.5, 3), grown(3.0, 4))
