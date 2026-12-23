"""`isinstance` and class patterns on values of no static type."""

from collections import Counter, deque
from dataclasses import dataclass
from typing import Any, Generic, TypeVar

T = TypeVar("T")


class Base:
    def name(self) -> str:
        return "base"


class Derived(Base):
    def name(self) -> str:
        return "derived"


class Mixed:
    pass


class Both(Derived, Mixed):
    pass


@dataclass
class Point:
    x: int
    y: int


class Box(Generic[T]):
    def __init__(self, item: T) -> None:
        self.item = item


class Refused(ValueError):
    pass


def kinds(value: Any) -> list[bool]:
    return [
        isinstance(value, int),
        isinstance(value, float),
        isinstance(value, bool),
        isinstance(value, str),
        isinstance(value, list),
        isinstance(value, dict),
        isinstance(value, set),
        isinstance(value, tuple),
    ]


def classes(value: object) -> list[bool]:
    return [
        isinstance(value, Base),
        isinstance(value, Derived),
        isinstance(value, Mixed),
        isinstance(value, (Point, Box)),
        isinstance(value, Refused),
    ]


def total(value: Any) -> int:
    if isinstance(value, bool):
        return -1
    if isinstance(value, int):
        n: int = value
        return n + 1
    if isinstance(value, (list, tuple)):
        return 100
    return 0


def where(value: Any) -> str:
    match value:
        case Point(x=0, y=y):
            return f"on the axis at {y}"
        case Point(x=x):
            return f"at {x}"
        case Derived():
            return "derived"
    return "nowhere"


def literal(value: Any) -> str:
    match value:
        case 3:
            return "three"
        case "x":
            return "ex"
        case True:
            return "yes"
        case None:
            return "nothing"
        case _:
            return "other"


def described(value: Any | None) -> str:
    if value is None:
        return "none"
    if isinstance(value, str):
        text: str = value
        return text.upper()
    return "other"


def caught() -> None:
    try:
        raise Refused("no")
    except ValueError as error:
        held: Any = error
        print(classes(held), isinstance(held, Point), isinstance(held, int))


items: list[Any] = [3, 3.0, True, "3", None, [1], {"a": 1}, {1}, (1, 2)]
for item in items:
    print(item, kinds(item), total(item))
print(kinds(Counter("aab")), kinds(deque([1])), kinds(kinds))
for thing in [Base(), Derived(), Both(), Mixed(), Point(1, 2), Box(3), 3]:
    print(classes(thing))
print(where(Point(0, 4)), where(Point(2, 3)), where(Both()), where(5))
print([literal(item) for item in [3, 3.0, "x", True, 1, None, [3]]])
print(described(None), described("up"), described(4))
caught()
