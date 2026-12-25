from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any


class Plain:
    pass


class Shape:
    def __eq__(self, other: object) -> bool:
        return isinstance(other, Shape)

    def __hash__(self) -> int:
        return -1


class Square(Shape):
    def __hash__(self) -> int:
        return 2**70


class NoHash:
    def __eq__(self, other: object) -> bool:
        return False


@dataclass(frozen=True)
class Row:
    name: int
    items: list[int]


@dataclass(frozen=True)
class One:
    value: float


@dataclass(frozen=True)
class Sub(One):
    more: int = field(default=3, hash=True, compare=False)


def show(value: object) -> None:
    try:
        print(hash(value))
    except TypeError as error:
        print("TypeError", str(error).split(":")[-1].strip().split(" ")[0])


def typed(shape: Shape, one: One) -> None:
    print(hash(shape), hash(one))


show(None)
show(True)
show(7)
show(-1)
show(2**64)
show(1.5)
show(float("inf"))
show((1, 2))
show((1, (2.5, None)))
show(One(2.0))
show(Sub(1.0))
show(Shape())
show(Square())
show([1])
show({1: 2})
show({3})
show((1, [2]))
show(NoHash())
show(Row(1, [2]))
plain = Plain()
o: object = plain
a: Any = plain
print(hash(plain) == hash(o) == hash(a), hash(plain) == hash(Plain()))
print(hash("ab") == hash(o if False else "ab"))
typed(Shape(), One(1.0))
typed(Square(), Sub(1.0))
print(hash(One(1.0)) == hash((1.0,)), hash(Sub(1.0)) == hash((1.0, 3)))
try:
    print(hash(Row(1, [2])))
except TypeError:
    print("row")
print(Sub(1.0) == Sub(1.0, 9), Sub(1.0) in {Sub(1.0, 9)}, Sub(1.0) in {Sub(1.0, 3)})
