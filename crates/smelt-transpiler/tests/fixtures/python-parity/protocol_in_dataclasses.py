from collections import deque
from dataclasses import dataclass
from typing import Protocol


class Named(Protocol):
    @property
    def name(self) -> str: ...


class Shape(Protocol):
    def area(self) -> int: ...


@dataclass(frozen=True)
class Tag:
    name: str


@dataclass
class Dog:
    name: str
    age: int


@dataclass(frozen=True)
class Square:
    side: int

    def area(self) -> int:
        return self.side**2


@dataclass(frozen=True)
class Box:
    label: Named
    shape: Shape


@dataclass
class Shelf:
    boxes: list[Box]
    owner: Named | None = None


box = Box(Tag("a"), Square(1))
same = Box(Tag("a"), Square(1))
other = Box(Dog("a", 3), Square(1))
print(box == same, box == other, box != other, box is same)
print(box, other)
print(
    [box] == [same],
    same in [box, other],
    [other, box].index(same),
    [box, same, other].count(box),
)
shelf = Shelf([box, other], Dog("d", 1))
print(
    shelf == Shelf([same, other], Dog("d", 1)),
    shelf == Shelf([same, other], Dog("d", 2)),
)
print(shelf, f"{shelf} {shelf.owner!s:>20}")


def queued() -> None:
    shapes: deque[Shape] = deque([Square(2)])
    print(shapes, len(shapes), shapes[0])


queued()
