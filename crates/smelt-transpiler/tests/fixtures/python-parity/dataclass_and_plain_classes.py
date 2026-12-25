from dataclasses import dataclass, field
from typing import ClassVar


# A plain class below a dataclass.
@dataclass
class Point:
    x: int
    y: int = 2
    limit: ClassVar[int] = 10

    def __post_init__(self) -> None:
        if self.x > self.limit:
            raise ValueError(f"{self.x} over {self.limit}")
        self.y += self.step()

    def step(self) -> int:
        return 1


class Plain(Point):
    def step(self) -> int:
        return 100


class Wider(Point):
    limit = 20

    def __init__(self, x: int) -> None:
        super().__init__(x, 7)
        self.name = "wider"


for make in (1, 11, 15, 25):
    try:
        print(Point(make))
    except ValueError as error:
        print("point", error)
    try:
        print(Plain(make))
    except ValueError as error:
        print("plain", error)
    try:
        wide = Wider(make)
        print(wide, wide.name)
    except ValueError as error:
        print("wider", error)


# A dataclass over a class with a constructor written by hand.
class Hand:
    def __init__(self, name: str) -> None:
        self.name = name
        self.seen = 0

    def text(self) -> str:
        return "hand"


@dataclass
class Over(Hand):
    size: int
    label: str = field(init=False)

    def __post_init__(self) -> None:
        super().__init__(f"over {self.size}")
        self.label = self.text()

    def text(self) -> str:
        return f"{self.name}/{self.seen}"


over = Over(3)
print(over, over.name, over.seen, over.label)


@dataclass
class Forgot(Hand):
    size: int


forgot = Forgot(4)
print(forgot)
try:
    print(forgot.name)
except AttributeError as error:
    print(error)
