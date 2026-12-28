from dataclasses import dataclass
from enum import Enum, IntEnum
from typing import Any, NamedTuple


class Outer:
    class Color(Enum):
        RED = "r"
        BLUE = "b"

    class Level(IntEnum):
        LOW = 1
        HIGH = 2

    class Point(NamedTuple):
        x: int
        y: int = 5

        def total(self) -> int:
            return self.x + self.y

    @dataclass(frozen=True)
    class Base:
        n: int

    class Child(Base):
        pass

    class Broken(Exception):
        pass


print(
    [color.name for color in Outer.Color],
    len(Outer.Color),
    Outer.Color["BLUE"],
    Outer.Color("r").name,
)
print(Outer.Level(2).name, Outer.Level.LOW < Outer.Level.HIGH, list(Outer.Level))
point = Outer.Point(1)
moved = point._replace(y=2)
x, y = moved
print(point, moved, x + y, moved.total(), moved == (1, 2), point[1])
bases: list[Outer.Base] = [Outer.Base(1), Outer.Child(2)]
for held in bases:
    print(
        held, type(held).__name__, type(held).__qualname__, held.__class__.__qualname__
    )
print(Outer.Child.__name__, Outer.Child.__qualname__, Outer.Color.__qualname__)
anything: list[Any] = [
    Outer.Child(3),
    Outer.Color.RED,
    1,
    "s",
    None,
    Outer.Point(3, 4),
    Outer.Broken("b"),
]
for item in anything:
    print(type(item).__name__, type(item).__qualname__, repr(item))
keys = {Outer.Base(1): "a", Outer.Base(2): "b"}
print(keys[Outer.Base(2)], keys)
try:
    raise Outer.Broken("x", 1)
except (Outer.Broken, ValueError) as error:
    print(type(error).__qualname__, type(error).__name__, repr(error))
