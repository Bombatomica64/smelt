"""The same of generic, inherited, named tuple and exception classes."""

from typing import Any, Generic, NamedTuple, TypeVar

T = TypeVar("T")


class Cell(Generic[T]):
    def __init__(self, item: T) -> None:
        self.item = item

    def get(self) -> T:
        return self.item


class Point(NamedTuple):
    x: int
    y: int = 2


class Base:
    count = 0

    def __init__(self) -> None:
        self._hidden = 1
        self.items: dict[str, int] = {}

    def name(self) -> str:
        return "base"

    @property
    def risky(self) -> int:
        raise ValueError("no")


class Child(Base):
    count = 5

    def name(self) -> str:
        return "child " + super().name()


class Failure(Exception):
    def __init__(self, code: int) -> None:
        super().__init__(f"code {code}")
        self.code = code


def look(v: Any) -> None:
    print(v._hidden, v.count, v.name())
    f = v.name
    print(f())
    v.items["a"] = 3
    v.items["a"] += 1
    print(v.items)
    try:
        print(v.risky)
    except ValueError as error:
        print("raised", error)


look(Base())
look(Child())
cells: list[Any] = [Cell(3), Cell("s")]
print([c.item for c in cells], cells[1].get())
cells[0].item = 4
print(cells[0].item)
p: Any = Point(1)
print(p.x + p.y, p)
try:
    raise Failure(7)
except Failure as error:
    held: Any = error
    print(held.code, held)
