"""`__str__ = __repr__`, and the orders `@total_ordering` makes."""

from abc import ABC, abstractmethod
from functools import total_ordering


class P:
    def __repr__(self) -> str:
        return "P"

    __str__ = __repr__

    def go(self) -> int:
        return 1

    run = go


def second_names() -> None:
    print(P(), P().run())


class Shape(ABC):
    @abstractmethod
    def area(self) -> float: ...

    @abstractmethod
    def __add__(self, o: "Shape") -> float: ...

    def __lt__(self, o: "Shape") -> bool:
        return self.area() < o.area()


class Sq(Shape):
    def __init__(self, s: float) -> None:
        self.s = s

    def area(self) -> float:
        return self.s * self.s

    def __add__(self, o: Shape) -> float:
        return self.area() + o.area()


class Ci(Shape):
    def area(self) -> float:
        return 3.0

    def __add__(self, o: Shape) -> float:
        return 100.0


@total_ordering
class Ver:
    def __init__(self, n: int) -> None:
        self.n = n

    def __eq__(self, o: object) -> bool:
        return isinstance(o, Ver) and self.n == o.n

    def __lt__(self, o: object) -> bool:
        if not isinstance(o, Ver):
            return NotImplemented
        return self.n < o.n


def made_orders() -> None:
    shapes: list[Shape] = [Sq(2.0), Ci()]
    for a in shapes:
        for b in shapes:
            print(a + b, a < b)
    print([s.area() for s in sorted(shapes)])
    print(Ver(1) < Ver(2), Ver(1) >= Ver(2), Ver(1) <= Ver(1), Ver(3) > Ver(2))
    try:
        print(Ver(1) >= 3)
    except TypeError as error:
        print(error)


second_names()
made_orders()
