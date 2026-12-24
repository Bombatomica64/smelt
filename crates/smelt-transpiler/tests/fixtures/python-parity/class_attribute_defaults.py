"""The value a class body gives an attribute (`side: float = 3.0`).

Every instance reads it until it has its own, and a subclass may give another.
"""

from abc import ABC, abstractmethod
from typing import ClassVar, Final

BASE = 10
step = 1


def made() -> int:
    print("made")
    return 3


class Square:
    side: float = 3.0
    name: str = "square"
    sizes: list[int] = [1, 2]
    table: dict[str, int] = {"a": 1}
    owner: str | None = None
    label: str | None = "k"
    pair: tuple[int, str] = (-1, "a")
    count = 4
    ratio = -0.5

    def half(self) -> float:
        return self.side / 2


class Computed:
    first: int = BASE * 2
    second: int = made()
    third: int = second + first
    each: list[int] = [step for _ in range(third - 21)]
    at_definition: int = step


step = 5
print("defined")

square = Square()
print(
    square.half(), square.name, square.sizes, square.table, square.count, square.ratio
)
print(square.owner, square.label, square.pair, Square.side, Square.name, Square.count)
square.side = 5.0
print(square.half(), Square().half(), Square.side)
computed = Computed()
print(
    computed.first,
    computed.second,
    computed.third,
    computed.each,
    computed.at_definition,
)


class Bag:
    """The class's one list, until an instance has its own."""

    items: list[int] = []

    def add(self, n: int) -> None:
        self.items.append(n)


a = Bag()
b = Bag()
a.add(1)
b.add(2)
print(a.items, b.items, Bag.items, a.items is b.items)
b.items = [9]
b.add(3)
print(a.items, b.items, Bag().items)


class Some:
    """An `__init__` that sets only some of them, and one of them sometimes."""

    side: float = 3.0
    n: int = 7
    total: int = 1

    def __init__(self, n: int, more: bool) -> None:
        self.n = n
        if more:
            self.total = self.total + 10


print(Some(1, True).side, Some(1, True).n, Some(1, True).total, Some(2, False).total)


class Base:
    side: float = 3.0
    name: str = "base"
    kind = "k"
    limit: ClassVar[int] = 1

    def text(self) -> str:
        return f"{self.name} {self.side} {self.kind} {self.limit}"


class Sub(Base):
    name: str = "sub"
    kind = "s"
    limit: ClassVar[int] = 2


class Third(Sub):
    side: float = 9.0


held: Base = Third()
print(Base().text(), Sub().text(), Third().text(), held.text(), held.name, held.kind)
print(Base.name, Sub.name, Sub.side, Third.name, Third.limit)


class Shape:
    """A constructor that reads the attribute sees the subclass's value."""

    side: float = 3.0
    steps: int = 2

    def __init__(self, scale: float = 1.0) -> None:
        self.area: float = self.side * self.side * scale


class Big(Shape):
    side: float = 4.0


class Bigger(Big):
    side: float = 5.0
    steps: int = 6

    def __init__(self) -> None:
        super().__init__(2.0)
        self.own = 1


print(
    Shape().area,
    Big().area,
    Big(0.5).area,
    Bigger().area,
    Bigger().side,
    Bigger().steps,
    Shape().steps,
)


class Page:
    """The same where None is a value a subclass may give."""

    title: str | None = None
    size: int | None = 5

    def __init__(self) -> None:
        self.given: tuple[str | None, int | None] = (self.title, self.size)


class Home(Page):
    title: str | None = "home"


class Empty(Home):
    size: int | None = None


print(Page().given, Page().title)
print(Home().given, Home().title, Home().size)
print(Empty().given, Empty().title, Empty().size)


class Named:
    """One that always stores it does not."""

    name: str = "unnamed"

    def __init__(self, name: str) -> None:
        self.name = name


class Nicknamed(Named):
    name: str = "nick"


print(Named("a").name, Nicknamed("b").name, Nicknamed.name)


class AppError(Exception):
    code: int = 500

    def __init__(self, message: str) -> None:
        super().__init__(message)
        self.text: str = f"{self.code}: {message}"


class NotFound(AppError):
    code: int = 404


class Plain(Exception):
    code: int = 1


class Other(Plain):
    code: int = 2


for error in (AppError("a"), NotFound("b")):
    print(error.text, error.code, error)
print(Plain("x").code, Other("y").code, Other("y"))


class Named2(ABC):
    sides: int = 0

    @abstractmethod
    def area(self) -> float: ...

    def text(self) -> str:
        return f"{self.sides} {self.area()}"


class Block(Named2):
    sides: int = 4

    def __init__(self, k: float) -> None:
        self.k = k

    def area(self) -> float:
        return self.k * self.k


print(Block(2.0).text())


class Left:
    x: int = 1

    def show(self) -> int:
        return self.x


class Right:
    y: str = "b"


class Both(Left, Right):
    x: int = 7


print(Both().show(), Both().y)


class Config:
    """Stored through the class, it is one value."""

    debug: bool = False
    level: Final = 1
    made: int = 0

    def __init__(self) -> None:
        Config.made += 1

    def text(self) -> str:
        return f"{self.debug} {self.level} {self.made}"

    @classmethod
    def twice(cls) -> int:
        return cls.level * 2


config = Config()
print(config.text())
Config.debug = True
print(config.text(), Config().debug, Config.made, Config.twice())


class Outer:
    names: ClassVar[list[str]] = ["a"]

    class Inner:
        depth: int = 2
        twice: int = depth * 2


print(Outer.Inner().twice, Outer.Inner.depth, Outer().names is Outer.names)
Outer.names.append("b")
print(Outer().names)


class Red:
    class Inner:
        side: int = 3

        def __init__(self) -> None:
            self.area: int = self.side * self.side


class Green:
    class Inner:
        side: int = 5


class Blue:
    class Inner(Red.Inner):
        side: int = 6


class Teal(Red.Inner):
    side: int = 4


class Lime(Green.Inner):
    side: int = 7


class Lowest(Blue.Inner):
    pass


print(Teal().area, Teal().side, Red.Inner().area, Green.Inner().side, Lime().side)
print(Blue.Inner().area, Blue.Inner().side, Lowest().area)
