from dataclasses import dataclass
from enum import IntEnum, StrEnum
from typing import ClassVar, NamedTuple


class Level(IntEnum):
    LOW = 1
    HIGH = 2


class Color(StrEnum):
    RED = "red"


@dataclass(frozen=True)
class Base:
    limit: ClassVar[int] = 4
    level: int

    def shown(self) -> str:
        return repr(self.level)


@dataclass(frozen=True)
class Child(Base):
    name: str
    size: float = 0.5


class Machine:
    def __init__(self, state: int, label: str = Color.RED) -> None:
        self.state = state
        self.label = label

    def is_level(self) -> bool:
        return isinstance(self.state, Level)

    def told(self) -> str:
        return type(self.label).__name__


class Robot(Machine):
    def __init__(self, state: int) -> None:
        super().__init__(state, "robot")


class Toy(Machine):
    pass


class Point(NamedTuple):
    x: int
    y: float


def main() -> None:
    child = Child(Level.LOW, Color.RED, 2)
    print(
        child,
        child.shown(),
        child == Child(1, "red", 2.0),
        child.level + 1,
        isinstance(child.name, Color),
        isinstance(child.size, int),
    )
    print(
        Child(level=3, name="b"),
        Child(3, "b").shown(),
        Base(Level.HIGH),
        hash(Base(Level.HIGH)) == hash(Base(2)),
    )
    for machine in (
        Machine(Level.LOW),
        Robot(Level.HIGH),
        Toy(state=Level.LOW, label="toy"),
        Machine(3),
    ):
        print(
            machine.is_level(), machine.told(), machine.state * 2, machine.label.upper()
        )
    p = Point(Level.LOW, 2.0)
    print(p, p.x + 1, isinstance(p.x, Level), p[0], p == (1, 2))


main()
