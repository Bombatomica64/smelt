"""Generic bodies that ask whether two values are equal, and no more."""

from collections import deque
from dataclasses import dataclass


@dataclass
class Point:
    x: int
    y: int


class Plain:
    def __init__(self, name: str) -> None:
        self.name = name


@dataclass
class Box[T]:
    held: T

    def holds(self, value: T) -> bool:
        return self.held == value


def same[T](left: T, right: T) -> bool:
    return left == right


def differ[T](left: T, right: T) -> bool:
    return left != right


def equal_lists[T](left: list[T], right: list[T]) -> bool:
    return left == right


def place[T](values: list[T], wanted: T) -> int:
    return values.index(wanted) if wanted in values else -1


def times[T](values: list[T], wanted: T) -> int:
    return values.count(wanted)


def without[T](values: list[T], unwanted: T) -> list[T]:
    values.remove(unwanted)
    return values


def equal_queues[T](left: deque[T], right: deque[T]) -> bool:
    return left == right


def distinct[T](values: list[T]) -> int:
    return len(set(values))


one = Plain("a")
number: int = 1
flag: int = True
print(same(1, 2), same(number, flag), same("a", "a"), same(None, None), differ(1, 2))
print(same(Point(1, 2), Point(1, 2)), same(one, one), same(one, Plain("a")))
print(
    same([1, 2], [1, 2]),
    same((1, "a"), (1, "b")),
    same({"a": 1}, {"a": 1}),
    same({1, 2}, {2, 1}),
)
print(
    equal_lists([Point(0, 0)], [Point(0, 0)]),
    equal_lists([one], [Plain("a")]),
)
print(
    place(["a", "b"], "b"),
    place([1, 2], 3),
    place([one], one),
    place([one], Plain("a")),
)
print(
    times([1, 1, flag, 2], 1),
    without([3, 4, 3], 3),
    without([one, Plain("b")], one)[0].name,
)
print(equal_queues(deque([1, 2]), deque([1, 2])), distinct([1, flag, 2]))
print(
    Box(1).holds(1),
    Box("a").holds("b"),
    Box(Point(1, 1)).holds(Point(1, 1)),
    same(Box(1), Box(1)),
    Box(1) == Box(2),
)
