"""Generic functions and classes that ask no more of a value than its text."""

from collections.abc import Callable
from dataclasses import dataclass


@dataclass
class Point:
    x: int
    y: int


class Named:
    def __init__(self, name: str) -> None:
        self.name = name

    def __str__(self) -> str:
        return f"named {self.name}"

    def __repr__(self) -> str:
        return f"Named({self.name!r})"


class Box[T]:
    def __init__(self, held: T) -> None:
        self.held = held

    def __repr__(self) -> str:
        return f"Box({self.held!r})"

    def text(self) -> str:
        return str(self.held)


def quoted[T](value: T) -> str:
    return f"{value} {value!r}"


def listed[T](values: list[T]) -> str:
    return str(values)


def paired[A, B](left: A, right: B) -> str:
    return repr((left, right))


def refused[T](value: T) -> T:
    raise ValueError(value)


def found[K, V](table: dict[K, V], key: K) -> V:
    return table[key]


def called[T](function: Callable[[T], str], value: T) -> str:
    return function(value)


print(quoted(3), quoted(2.0), quoted("it's"), quoted(True), quoted(None))
print(quoted(Point(1, 2)), quoted(Named("a")), quoted(Box(Named("b"))))
print(quoted([1, 2]), quoted({"a": 1.0}), quoted((1, "b")), quoted({4}))
print(listed(["a", "b"]), listed([Named("c")]), listed([Box(1)]))
print(paired("a", 1), paired(Point(0, 0), None))
print(Box("held").text(), Box(7), Box(Box("in")))
print(called(lambda text: text + "!", "hey"))

try:
    refused(Named("d"))
except ValueError as error:
    print(error, repr(error))

try:
    found({1: "one"}, 2)
except KeyError as error:
    print(error, repr(error))

try:
    found({"a": 1}, "b")
except KeyError as error:
    print(error, repr(error))
print(found({(1, 2): "pair"}, (1, 2)))
