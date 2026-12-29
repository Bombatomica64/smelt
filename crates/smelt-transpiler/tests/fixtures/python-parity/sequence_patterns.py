from collections import deque
from collections.abc import Sequence
from dataclasses import dataclass


def told(value: tuple[int, str] | list[int]) -> str:
    match value:
        case (1, name):
            return f"one {name}"
        case [a, *rest] if len(rest) > 1:
            return f"{a} then {rest}"
        case [a, b]:
            return f"two {a} {b}"
        case []:
            return "none"
        case _:
            return "other"


def point(p: tuple[int, int]) -> str:
    match p:
        case (0, 0):
            return "origin"
        case (x, 0) | (0, x):
            return f"axis {x}"
        case (x, y):
            return f"{x},{y}"


print(
    told((1, "a")), told((2, "b")), told([1, 2, 3]), told([]), told([5]), told([7, 8])
)
print(point((0, 0)), point((3, 0)), point((0, 4)), point((1, 2)))


@dataclass
class Point:
    x: int
    y: int


def command(line: str) -> str:
    match line.split():
        case ["go", direction]:
            return f"go {direction}"
        case ["pick", *items] if items:
            return f"pick {len(items)} {items}"
        case ["quit" | "exit"]:
            return "bye"
        case [first, *_, last]:
            return f"{first}..{last}"
        case [only]:
            return f"only {only}"
        case []:
            return "empty"
        case _:
            return "?"


def nested(value: list[tuple[str, list[int]]]) -> str:
    match value:
        case [(name, [1, *rest])]:
            return f"one {name} {rest}"
        case [(name, [])] | [_, (name, [])]:
            return f"none {name}"
        case [(a, _), (b, [*all_of])]:
            return f"{a}{b}{all_of}"
        case _:
            return "other"


def loose(value: object) -> str:
    match value:
        case [1, x]:
            return f"one {x}"
        case (a, b, *c):
            return f"{a} {b} {c}"
        case [Point(x=px), *_] | Point(x=px):
            return f"point {px}"
        case str():
            return "text"
        case _:
            return "no"


def held(value: list[int] | tuple[str, int] | str | None) -> str:
    match value:
        case [x, y]:
            return f"two {x!r} {y}"
        case [x, *_]:
            return f"some {x}"
        case None:
            return "none"
        case _:
            return f"rest {value!r}"


def ends(value: list[int] | tuple[int, str, str, int]) -> str:
    match value:
        case [first, *middle, last]:
            return f"{first} {middle} {last}"
        case _:
            return "short"


def queue(value: deque[int]) -> int:
    match value:
        case [a, *_, b]:
            return a * 10 + b
        case [a]:
            return a
        case _:
            return -1


def pair(a: int, b: int) -> str:
    match a, b:
        case 0, 0:
            return "zero"
        case (n, 0) | (0, n):
            return f"axis {n}"
        case (1, _) as whole:
            return f"whole {whole}"
        case _:
            return "none"


for text in ["go north", "pick", "pick a b", "exit", "a b c", "x", "", "go a b"]:
    print(command(text))
print(nested([("a", [1, 2, 3])]), nested([("b", [])]), nested([("c", [4]), ("d", [])]))
print(nested([("e", [4]), ("f", [5, 6])]), nested([]))
print(
    loose([1, 2]),
    loose((3, 4, 5)),
    loose([Point(7, 8)]),
    loose(Point(1, 2)),
    loose("ab"),
    loose([]),
    loose({1: 2, 3: 4}),
)
print(held([1, 2]), held(("a", 2)), held([1]), held([]), held("ab"), held(None))
print(ends([1, 2, 3, 4]), ends([1, 2]), ends([1]), ends((1, "a", "b", 2)))
print(queue(deque([1, 2, 3])), queue(deque([4])), queue(deque()))
print(pair(0, 0), pair(3, 0), pair(0, 4), pair(1, 1), pair(2, 2))
